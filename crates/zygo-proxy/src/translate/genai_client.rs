//! genai client → Messages, and Messages SSE → genai SSE (AP§7.1).

use http::StatusCode;
use serde_json::{json, Map, Value};
use zygo_config::Facts;

use super::responses_client::is_format_or_separator;
use super::{input_of, s, Target};
use crate::errors::ZygoError;
use crate::pipeline::Adjustment;
use crate::tee::HOLD_MAX;

/// The default `max_tokens` when neither the request nor model facts specify one (F11).
const DEFAULT_MAX_TOKENS: u64 = 4096;

/// The longest upstream error message echoed in a Gemini SSE error chunk.
const ECHO_MAX: usize = 512;

/// A genai request body as a Messages request body for `model` (AP§7.1).
///
/// `t` is accepted for thought-signature decoding in N7. `labels` are never copied onto the output.
pub fn request(req: &Value, model: &str, t: &Target, facts: Option<&Facts>) -> Result<(Value, Vec<Adjustment>), ZygoError> {
    let _ = t;
    let obj = req.as_object().ok_or_else(|| bad("request body must be a JSON object"))?;
    if obj.get("cachedContent").is_some_and(|v| !v.is_null()) {
        return Err(bad("cachedContent: zygo keeps no state"));
    }

    let system = system_text(obj.get("systemInstruction"))?;
    let messages = convert_contents(obj.get("contents"))?;
    let tools = convert_tools(obj.get("tools"))?;
    let (max_tokens, temperature, top_p) = generation_config(obj.get("generationConfig"), facts)?;

    let mut out = Map::new();
    out.insert("model".into(), json!(model));
    if let Some(sys) = system {
        out.insert("system".into(), Value::String(sys));
    }
    out.insert("messages".into(), Value::Array(messages));
    out.insert("max_tokens".into(), json!(max_tokens));
    if let Some(temp) = temperature {
        out.insert("temperature".into(), temp);
    }
    if let Some(tp) = top_p {
        out.insert("top_p".into(), tp);
    }
    if !tools.is_empty() {
        out.insert("tools".into(), Value::Array(tools));
    }
    out.insert("stream".into(), Value::Bool(true));

    Ok((Value::Object(out), Vec::new()))
}

fn bad(message: impl Into<String>) -> ZygoError {
    ZygoError::bad_request(message)
}

/// Joins `systemInstruction.parts[].text` (skipping `thought: true` parts) with `"\n\n"`.
fn system_text(v: Option<&Value>) -> Result<Option<String>, ZygoError> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
    let obj = v.as_object().ok_or_else(|| bad("systemInstruction must be an object"))?;
    let Some(parts) = obj.get("parts").filter(|p| !p.is_null()) else { return Ok(None) };
    let arr = parts.as_array().ok_or_else(|| bad("systemInstruction.parts must be an array"))?;
    let mut texts = Vec::new();
    for p in arr {
        if is_thought(p) {
            continue;
        }
        if let Some(text) = s(p, "text").filter(|t| !t.is_empty()) {
            texts.push(text);
        }
    }
    if texts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(texts.join("\n\n")))
    }
}

fn is_thought(part: &Value) -> bool {
    part.get("thought").and_then(Value::as_bool) == Some(true)
}

/// Converts `contents[]` to alternating Messages `messages[]`, assigning deterministic synthetic tool IDs `call_<n>`.
fn convert_contents(v: Option<&Value>) -> Result<Vec<Value>, ZygoError> {
    let arr = v.and_then(Value::as_array).ok_or_else(|| bad("contents must be an array"))?;
    let mut messages: Vec<(&'static str, Vec<Value>)> = Vec::new();
    let mut call_counter: usize = 0;
    let mut last_model_calls: Vec<(String, String)> = Vec::new();
    let mut response_cursor: usize = 0;

    for turn in arr {
        let obj = turn.as_object().ok_or_else(|| bad("contents item must be an object"))?;
        let role = match obj.get("role").and_then(Value::as_str) {
            Some("user") => "user",
            Some("model") => "assistant",
            Some(_) => return Err(bad("contents: unknown role")),
            None => return Err(bad("contents: missing role")),
        };
        if role == "assistant" {
            last_model_calls.clear();
            response_cursor = 0;
        }

        let parts = match obj.get("parts") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(p)) => p.as_slice(),
            Some(_) => return Err(bad("contents.parts must be an array")),
        };

        for part in parts {
            if is_thought(part) {
                continue;
            }
            if let Some(text) = part.get("text") {
                let text = text.as_str().ok_or_else(|| bad("part.text must be a string"))?;
                if !text.is_empty() {
                    push_block(&mut messages, role, json!({"type": "text", "text": text}));
                }
            } else if let Some(fc) = part.get("functionCall") {
                if role != "assistant" {
                    return Err(bad("functionCall must be in a model turn"));
                }
                let name = s(fc, "name").filter(|n| !n.is_empty()).ok_or_else(|| bad("functionCall: missing name"))?;
                let args = match fc.get("args") {
                    None | Some(Value::Null) => json!({}),
                    Some(a) if a.is_object() => a.clone(),
                    Some(_) => return Err(bad("functionCall.args must be an object")),
                };
                let id = format!("call_{call_counter}");
                call_counter += 1;
                last_model_calls.push((id.clone(), name.to_owned()));
                push_block(&mut messages, "assistant", json!({"type": "tool_use", "id": id, "name": name, "input": args}));
            } else if let Some(fr) = part.get("functionResponse") {
                if role != "user" {
                    return Err(bad("functionResponse must be in a user turn"));
                }
                let name = s(fr, "name").filter(|n| !n.is_empty()).ok_or_else(|| bad("functionResponse: missing name"))?;
                let (call_id, call_name) =
                    last_model_calls.get(response_cursor).ok_or_else(|| bad("functionResponse: no matching preceding functionCall"))?;
                if call_name != name {
                    return Err(bad("functionResponse name does not match preceding functionCall"));
                }
                response_cursor += 1;
                let content = function_response_content(fr.get("response"));
                push_block(&mut messages, "user", json!({"type": "tool_result", "tool_use_id": call_id, "content": content}));
            }
        }

        if role == "user" && response_cursor == last_model_calls.len() {
            last_model_calls.clear();
            response_cursor = 0;
        }
    }

    Ok(messages.into_iter().map(|(role, content)| json!({"role": role, "content": content})).collect())
}

/// Appends `block` to the last message when it has the same role (merging consecutive turns), keeping `tool_result`
/// blocks before non-tool-result blocks in a user message.
fn push_block(messages: &mut Vec<(&'static str, Vec<Value>)>, role: &'static str, block: Value) {
    match messages.last_mut() {
        Some((r, content)) if *r == role => {
            if s(&block, "type") == Some("tool_result") {
                let at = content.iter().take_while(|x| s(x, "type") == Some("tool_result")).count();
                content.insert(at, block);
            } else {
                content.push(block);
            }
        }
        _ => messages.push((role, vec![block])),
    }
}

/// Extracts `tool_result.content` from a Gemini `functionResponse.response` field.
fn function_response_content(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(o)) if o.len() == 1 => {
            if let Some(out) = o.get("output").and_then(Value::as_str) {
                out.to_owned()
            } else {
                Value::Object(o.clone()).to_string()
            }
        }
        Some(other) => other.to_string(),
    }
}

/// Converts `tools[].functionDeclarations[]` to Messages `tools[]` with lowercased JSON Schema type names.
fn convert_tools(v: Option<&Value>) -> Result<Vec<Value>, ZygoError> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let arr = v.as_array().ok_or_else(|| bad("tools must be an array"))?;
    let mut out = Vec::new();
    for entry in arr {
        let Some(decls) = entry.get("functionDeclarations").and_then(Value::as_array) else {
            continue;
        };
        for fd in decls {
            let name = s(fd, "name").filter(|n| !n.is_empty()).ok_or_else(|| bad("functionDeclaration: missing name"))?;
            let mut schema = match fd.get("parameters") {
                None | Some(Value::Null) => json!({"type": "object"}),
                Some(p) if p.is_object() => p.clone(),
                Some(_) => return Err(bad("functionDeclaration.parameters must be an object")),
            };
            lowercase_schema_types(&mut schema);
            let mut tool = Map::new();
            tool.insert("name".into(), json!(name));
            if let Some(desc) = fd.get("description").filter(|d| d.is_string()) {
                tool.insert("description".into(), desc.clone());
            }
            tool.insert("input_schema".into(), schema);
            out.push(Value::Object(tool));
        }
    }
    Ok(out)
}

/// Recursively lowercases Gemini schema `type` values (`"OBJECT"` → `"object"`, `"STRING"` → `"string"`, etc.).
fn lowercase_schema_types(v: &mut Value) {
    let Some(obj) = v.as_object_mut() else { return };
    if let Some(ty) = obj.get_mut("type") {
        match ty {
            Value::String(s) => *s = s.to_ascii_lowercase(),
            Value::Array(items) => {
                for item in items {
                    if let Value::String(s) = item {
                        *s = s.to_ascii_lowercase();
                    }
                }
            }
            _ => {}
        }
    }
    for key in ["properties", "$defs", "definitions"] {
        if let Some(Value::Object(map)) = obj.get_mut(key) {
            for child in map.values_mut() {
                lowercase_schema_types(child);
            }
        }
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        if let Some(Value::Array(items)) = obj.get_mut(key) {
            for child in items {
                lowercase_schema_types(child);
            }
        }
    }
    if let Some(items) = obj.get_mut("items") {
        match items {
            Value::Object(_) => lowercase_schema_types(items),
            Value::Array(arr) => {
                for child in arr {
                    lowercase_schema_types(child);
                }
            }
            _ => {}
        }
    }
    for key in ["additionalProperties", "not", "if", "then", "else"] {
        if let Some(child) = obj.get_mut(key)
            && child.is_object()
        {
            lowercase_schema_types(child);
        }
    }
}

/// Maps `generationConfig.maxOutputTokens`, `temperature`, `topP` within model facts.
fn generation_config(v: Option<&Value>, facts: Option<&Facts>) -> Result<(u64, Option<Value>, Option<Value>), ZygoError> {
    let fact_max = facts.map(|f| f.max_output_tokens).filter(|&n| n > 0);
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok((fact_max.unwrap_or(DEFAULT_MAX_TOKENS), None, None));
    };
    let obj = v.as_object().ok_or_else(|| bad("generationConfig must be an object"))?;
    let max_tokens = match obj.get("maxOutputTokens") {
        None | Some(Value::Null) => fact_max.unwrap_or(DEFAULT_MAX_TOKENS),
        Some(n) => {
            let n = n.as_u64().filter(|&n| n > 0).ok_or_else(|| bad("generationConfig.maxOutputTokens must be a positive integer"))?;
            match fact_max {
                Some(cap) => n.min(cap),
                None => n,
            }
        }
    };
    let temperature = match obj.get("temperature") {
        None | Some(Value::Null) => None,
        Some(n) if n.is_number() => Some(n.clone()),
        Some(_) => return Err(bad("generationConfig.temperature must be a number")),
    };
    let top_p = match obj.get("topP") {
        None | Some(Value::Null) => None,
        Some(n) if n.is_number() => Some(n.clone()),
        Some(_) => return Err(bad("generationConfig.topP must be a number")),
    };
    Ok((max_tokens, temperature, top_p))
}

// ---- Messages SSE → genai SSE (AP§7.1) ----

/// Formats one genai JSON chunk as an SSE frame (`"data: <compact JSON>\n\n"`).
pub fn format_chunk(v: &Value) -> Vec<u8> {
    format!("data: {v}\n\n").into_bytes()
}

/// Messages usage: input, cache read, cache write, output (absent = 0).
type Usage = [u64; 4];

fn usage_fields(u: Option<&Value>) -> Usage {
    let n = |k: &str| u.and_then(|u| u.get(k)).and_then(Value::as_u64).unwrap_or(0);
    [n("input_tokens"), n("cache_read_input_tokens"), n("cache_creation_input_tokens"), n("output_tokens")]
}

fn usage_metadata(u: Usage) -> Value {
    let prompt = u[0] + u[1] + u[2];
    let mut m = Map::new();
    m.insert("promptTokenCount".into(), json!(prompt));
    if u[1] > 0 {
        m.insert("cachedContentTokenCount".into(), json!(u[1]));
    }
    m.insert("candidatesTokenCount".into(), json!(u[3]));
    m.insert("totalTokenCount".into(), json!(prompt + u[3]));
    Value::Object(m)
}

fn finish_reason(stop_reason: Option<&str>) -> &'static str {
    match stop_reason {
        None | Some("end_turn" | "stop_sequence" | "tool_use") => "STOP",
        Some("max_tokens" | "model_context_window_exceeded") => "MAX_TOKENS",
        Some("refusal") => "SAFETY",
        Some(_) => "OTHER",
    }
}

fn cut(x: &str) -> String {
    x.chars().take(ECHO_MAX).map(|c| if c.is_control() || is_format_or_separator(c) { '?' } else { c }).collect()
}

fn error_chunk(status: StatusCode, message: &str) -> Value {
    let gstatus = match status {
        StatusCode::BAD_REQUEST => "INVALID_ARGUMENT",
        StatusCode::UNAUTHORIZED => "UNAUTHENTICATED",
        StatusCode::FORBIDDEN => "PERMISSION_DENIED",
        StatusCode::NOT_FOUND => "NOT_FOUND",
        StatusCode::TOO_MANY_REQUESTS => "RESOURCE_EXHAUSTED",
        StatusCode::NOT_IMPLEMENTED => "UNIMPLEMENTED",
        StatusCode::INTERNAL_SERVER_ERROR => "INTERNAL",
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => "UNAVAILABLE",
        StatusCode::GATEWAY_TIMEOUT => "DEADLINE_EXCEEDED",
        s if s.is_client_error() => "INVALID_ARGUMENT",
        _ => "INTERNAL",
    };
    json!({"error": {"code": status.as_u16(), "message": cut(message), "status": gstatus}})
}

fn error_type_status(ty: &str) -> StatusCode {
    match ty {
        "invalid_request_error" => StatusCode::BAD_REQUEST,
        "authentication_error" => StatusCode::UNAUTHORIZED,
        "permission_error" => StatusCode::FORBIDDEN,
        "not_found_error" => StatusCode::NOT_FOUND,
        "rate_limit_error" => StatusCode::TOO_MANY_REQUESTS,
        "overloaded_error" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::BAD_GATEWAY,
    }
}

struct OpenCall {
    index: u64,
    name: String,
    args: String,
    saw_delta: bool,
}

/// Messages SSE → genai `data: {...}\n\n` chunks for one streaming response (AP§7.1).
#[derive(Default)]
pub struct Encoder {
    buf: Vec<u8>,
    data: Option<Vec<u8>>,
    open_text_index: Option<u64>,
    open_call: Option<OpenCall>,
    usage: Usage,
    stop_reason: Option<String>,
    ended: bool,
}

impl Encoder {
    pub fn new() -> Encoder {
        Encoder::default()
    }

    /// Feeds Messages SSE bytes and returns completed genai JSON chunks.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while !self.ended {
            let Some(i) = rest.iter().position(|&b| b == b'\n') else {
                if !self.check_hold(rest.len(), 0, 0, &mut out) {
                    break;
                }
                self.buf.extend_from_slice(rest);
                break;
            };
            let head = &rest[..i];
            rest = &rest[i + 1..];
            if self.buf.is_empty() {
                self.line(head, &mut out);
            } else if self.check_hold(head.len(), 0, 0, &mut out) {
                self.buf.extend_from_slice(head);
                let line = std::mem::take(&mut self.buf);
                self.line(&line, &mut out);
            }
        }
        out
    }

    /// Emits a terminal Gemini error chunk if the stream has not ended.
    pub fn fail(&mut self, status: StatusCode, message: &str) -> Vec<Value> {
        if self.ended {
            return Vec::new();
        }
        self.free();
        self.ended = true;
        vec![error_chunk(status, message)]
    }

    /// Flushes any remaining buffered line/event and closes with an error chunk if no `message_stop` arrived.
    pub fn finish(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        if self.ended {
            return out;
        }
        let tail = std::mem::take(&mut self.buf);
        if !tail.is_empty() {
            self.line(&tail, &mut out);
        }
        if let Some(d) = self.data.take().filter(|_| !self.ended) {
            self.dispatch(&d, &mut out);
        }
        if !self.ended {
            self.free();
            self.ended = true;
            out.push(error_chunk(StatusCode::BAD_GATEWAY, "upstream stream ended early"));
        }
        out
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    fn free(&mut self) {
        self.buf.clear();
        self.data = None;
        self.open_text_index = None;
        self.open_call = None;
    }

    fn check_hold(&mut self, extra_line: usize, extra_data: usize, extra_args: usize, out: &mut Vec<Value>) -> bool {
        let line = self.buf.len().saturating_add(extra_line);
        let data = self.data.as_ref().map_or(0, Vec::len).saturating_add(extra_data);
        let args = self.open_call.as_ref().map_or(0, |c| c.args.len()).saturating_add(extra_args);
        if extra_args > 0 {
            if args <= HOLD_MAX {
                return true;
            }
        } else if line.saturating_add(data) <= HOLD_MAX {
            return true;
        }
        self.free();
        self.ended = true;
        out.push(error_chunk(StatusCode::BAD_GATEWAY, "upstream event too long"));
        false
    }

    fn line(&mut self, line: &[u8], out: &mut Vec<Value>) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            if let Some(d) = self.data.take() {
                self.dispatch(&d, out);
            }
        } else if let Some(d) = line.strip_prefix(b"data:") {
            let d = d.strip_prefix(b" ").unwrap_or(d);
            if !self.check_hold(0, d.len() + usize::from(self.data.is_some()), 0, out) {
                return;
            }
            match &mut self.data {
                Some(held) => {
                    held.push(b'\n');
                    held.extend_from_slice(d);
                }
                None => self.data = Some(d.to_vec()),
            }
        }
    }

    fn dispatch(&mut self, d: &[u8], out: &mut Vec<Value>) {
        let Ok(v) = serde_json::from_slice::<Value>(d) else {
            self.free();
            self.ended = true;
            out.push(error_chunk(StatusCode::BAD_GATEWAY, "upstream event is not JSON"));
            return;
        };
        let ty = s(&v, "type").unwrap_or("");
        let index = v.get("index").and_then(Value::as_u64);
        match ty {
            "message_start" => {
                self.usage = usage_fields(v.get("message").and_then(|m| m.get("usage")));
            }
            "content_block_start" => {
                self.close_call(out);
                self.open_text_index = None;
                if let (Some(i), Some(cb)) = (index, v.get("content_block")) {
                    match s(cb, "type").unwrap_or("") {
                        "text" => self.open_text_index = Some(i),
                        "tool_use" => {
                            let name = s(cb, "name").unwrap_or("").to_owned();
                            let args = cb.get("input").map_or_else(|| "{}".to_owned(), Value::to_string);
                            self.open_call = Some(OpenCall { index: i, name, args, saw_delta: false });
                        }
                        _ => {}
                    }
                }
            }
            "content_block_delta" => {
                let (Some(i), Some(delta)) = (index, v.get("delta")) else { return };
                match s(delta, "type") {
                    Some("text_delta") if self.open_text_index == Some(i) => {
                        if let Some(text) = s(delta, "text").filter(|t| !t.is_empty()) {
                            out.push(json!({
                                "candidates": [{
                                    "content": { "role": "model", "parts": [{ "text": text }] },
                                    "index": 0
                                }]
                            }));
                        }
                    }
                    Some("input_json_delta") if self.open_call.as_ref().is_some_and(|c| c.index == i) => {
                        let Some(part) = s(delta, "partial_json").filter(|p| !p.is_empty()) else { return };
                        if let Some(c) = &mut self.open_call
                            && !c.saw_delta
                        {
                            c.saw_delta = true;
                            c.args.clear();
                        }
                        if self.check_hold(0, 0, part.len(), out)
                            && let Some(c) = &mut self.open_call
                        {
                            c.args.push_str(part);
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                if self.open_text_index == index && index.is_some() {
                    self.open_text_index = None;
                }
                if self.open_call.as_ref().is_some_and(|c| Some(c.index) == index) {
                    self.close_call(out);
                }
            }
            "message_delta" => {
                if let Some(r) = v.get("delta").and_then(|d| s(d, "stop_reason")) {
                    self.stop_reason = Some(r.to_owned());
                }
                for (have, new) in self.usage.iter_mut().zip(usage_fields(v.get("usage"))) {
                    *have = (*have).max(new);
                }
            }
            "message_stop" => {
                if self.stop_reason.as_deref() == Some("refusal") {
                    self.open_call = None;
                } else {
                    self.close_call(out);
                }
                self.open_text_index = None;
                out.push(json!({
                    "candidates": [{
                        "content": { "role": "model", "parts": [] },
                        "finishReason": finish_reason(self.stop_reason.as_deref()),
                        "index": 0
                    }],
                    "usageMetadata": usage_metadata(self.usage)
                }));
                self.ended = true;
            }
            "error" => {
                let e = v.get("error");
                let status = e.and_then(|e| s(e, "type")).map_or(StatusCode::BAD_GATEWAY, error_type_status);
                let message = e.and_then(|e| s(e, "message")).unwrap_or("upstream error");
                self.free();
                self.ended = true;
                out.push(error_chunk(status, message));
            }
            _ => {}
        }
    }

    fn close_call(&mut self, out: &mut Vec<Value>) {
        let Some(c) = self.open_call.take() else { return };
        let args = input_of(Some(&c.args));
        out.push(json!({
            "candidates": [{
                "content": { "role": "model", "parts": [{ "functionCall": { "name": c.name, "args": args } }] },
                "index": 0
            }]
        }));
    }
}
