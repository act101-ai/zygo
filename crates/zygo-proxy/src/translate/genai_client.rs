//! genai client → Messages, and Messages SSE → genai SSE (AP§7.1).

use http::StatusCode;
use serde_json::{json, Map, Value};
use zygo_config::{Effort, Facts, Reasoning};

use super::reasoning::{decode_thinking, encode_thinking, MARK_MAX};
use super::responses_client::is_format_or_separator;
use super::{input_of, s, Target};
use crate::errors::ZygoError;
use crate::pipeline::Adjustment;
use crate::tee::HOLD_MAX;

/// The default `max_tokens` when neither the request nor model facts specify one (F11).
const DEFAULT_MAX_TOKENS: u64 = 4096;

/// Minimum `budget_tokens` accepted by the Anthropic Messages API when thinking is enabled.
const MIN_THINKING_BUDGET: u64 = 1024;

/// Default `budget_tokens` used when `thinkingBudget == -1`, capped to half of `max_tokens` (AP§7.1).
const DEFAULT_THINKING_BUDGET: u64 = 8192;

/// Mapped `budget_tokens` values for `thinkingLevel` (`LOW` / `MEDIUM` / `HIGH`, D9).
const LEVEL_LOW_BUDGET: u64 = 2048;
const LEVEL_MEDIUM_BUDGET: u64 = 8192;
const LEVEL_HIGH_BUDGET: u64 = 16384;

/// The longest upstream error message echoed in a Gemini SSE error chunk.
const ECHO_MAX: usize = 512;

/// Refusal text for requests carrying a `googleSearch` tool (AP§7.5).
const WEB_SEARCH_UNAVAILABLE: &str = "zygo: web search is not available with a profile";

/// A genai request body as a Messages request body for `model` (AP§7.1).
///
/// `t` binds `thoughtSignature` decoding to the target provider and upstream model.
/// `labels` are never copied onto the output.
pub fn request(req: &Value, model: &str, t: &Target, facts: Option<&Facts>) -> Result<(Value, Vec<Adjustment>), ZygoError> {
    let obj = req.as_object().ok_or_else(|| bad("request body must be a JSON object"))?;
    if obj.get("cachedContent").is_some_and(|v| !v.is_null()) {
        return Err(bad("cachedContent: zygo keeps no state"));
    }

    let system = system_text(obj.get("systemInstruction"))?;
    let messages = convert_contents(obj.get("contents"), t)?;
    let mut adj = Vec::new();
    let tools = convert_tools(obj.get("tools"), &mut adj)?;
    let missing_tool_thinking = last_model_tool_turn_lacks_thinking(&messages);
    let cfg = generation_config(obj.get("generationConfig"), facts, !missing_tool_thinking, &mut adj)?;

    let mut out = Map::new();
    out.insert("model".into(), json!(model));
    if let Some(sys) = system {
        out.insert("system".into(), Value::String(sys));
    }
    out.insert("messages".into(), Value::Array(messages));
    out.insert("max_tokens".into(), json!(cfg.max_tokens));
    if let Some(thinking) = cfg.thinking {
        if cfg.temperature.is_some() {
            adj.push(Adjustment("temperature_dropped_thinking".into()));
        }
        if cfg.top_p.is_some() {
            adj.push(Adjustment("top_p_dropped_thinking".into()));
        }
        out.insert("thinking".into(), thinking);
        if let Some(eff) = cfg.effort
            && let Some(chosen) = choose_effort(eff, facts)
        {
            out.insert("output_config".into(), json!({"effort": chosen}));
        }
    } else {
        if let Some(temp) = cfg.temperature {
            out.insert("temperature".into(), temp);
        }
        if let Some(tp) = cfg.top_p {
            out.insert("top_p".into(), tp);
        }
    }
    if !tools.is_empty() {
        out.insert("tools".into(), Value::Array(tools));
    }
    out.insert("stream".into(), Value::Bool(true));

    Ok((Value::Object(out), adj))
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

/// Converts `contents[]` to alternating Messages `messages[]`, assigning deterministic synthetic tool IDs `call_<n>`
/// and decoding `thoughtSignature` blocks bound to `t`.
fn convert_contents(v: Option<&Value>, t: &Target) -> Result<Vec<Value>, ZygoError> {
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
            if response_cursor < last_model_calls.len() {
                return Err(bad("functionCall missing matching functionResponse"));
            }
            last_model_calls.clear();
            response_cursor = 0;
        }

        let parts = match obj.get("parts") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(p)) => p.as_slice(),
            Some(_) => return Err(bad("contents.parts must be an array")),
        };

        for part in parts {
            if role == "assistant"
                && let Some(sig) = s(part, "thoughtSignature")
                && let Some(block) = decode_thinking(sig, t)
                && !assistant_has_block(&messages, &block)
            {
                push_block(&mut messages, "assistant", block);
            }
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

fn assistant_has_block(messages: &[(&'static str, Vec<Value>)], block: &Value) -> bool {
    matches!(messages.last(), Some(("assistant", content)) if content.iter().any(|b| b == block))
}

/// AP§7.1: true when the last assistant message contains a `tool_use` block and no valid thinking block.
fn last_model_tool_turn_lacks_thinking(messages: &[Value]) -> bool {
    let Some(last) = messages.iter().rev().find(|m| s(m, "role") == Some("assistant")) else {
        return false;
    };
    let Some(content) = last.get("content").and_then(Value::as_array) else {
        return false;
    };
    let has_call = content.iter().any(|b| s(b, "type") == Some("tool_use"));
    let has_thinking = content.iter().any(|b| matches!(s(b, "type"), Some("thinking" | "redacted_thinking")));
    has_call && !has_thinking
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
///
/// Per AP§7.5, `search_web` is removed with adjustment `tool_removed:search_web`, and any `googleSearch` (or
/// `google_search`) tool entry is refused with HTTP 501 `UNIMPLEMENTED`.
fn convert_tools(v: Option<&Value>, adj: &mut Vec<Adjustment>) -> Result<Vec<Value>, ZygoError> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    let arr = v.as_array().ok_or_else(|| bad("tools must be an array"))?;
    let mut out = Vec::new();
    for entry in arr {
        if let Some(obj) = entry.as_object()
            && (obj.get("googleSearch").is_some_and(|v| !v.is_null()) || obj.get("google_search").is_some_and(|v| !v.is_null()))
        {
            return Err(ZygoError::new(StatusCode::NOT_IMPLEMENTED, "zygo_web_search_unavailable", WEB_SEARCH_UNAVAILABLE));
        }
        let Some(decls) = entry.get("functionDeclarations").and_then(Value::as_array) else {
            continue;
        };
        for fd in decls {
            let name = s(fd, "name").filter(|n| !n.is_empty()).ok_or_else(|| bad("functionDeclaration: missing name"))?;
            if name == "search_web" {
                adj.push(Adjustment("tool_removed:search_web".into()));
                continue;
            }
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

struct GenConfig {
    max_tokens: u64,
    temperature: Option<Value>,
    top_p: Option<Value>,
    thinking: Option<Value>,
    effort: Option<Effort>,
}

/// Maps `generationConfig.maxOutputTokens`, `temperature`, `topP`, and `thinkingConfig` within model facts.
fn generation_config(v: Option<&Value>, facts: Option<&Facts>, allow_thinking: bool, adj: &mut Vec<Adjustment>) -> Result<GenConfig, ZygoError> {
    let fact_max = facts.map(|f| f.max_output_tokens).filter(|&n| n > 0);
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(GenConfig { max_tokens: fact_max.unwrap_or(DEFAULT_MAX_TOKENS), temperature: None, top_p: None, thinking: None, effort: None });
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
    let (thinking, effort) = thinking_config(obj.get("thinkingConfig"), max_tokens, facts, allow_thinking, adj)?;
    Ok(GenConfig { max_tokens, temperature, top_p, thinking, effort })
}

/// Maps `effort` to the exact level in `facts.effort_levels` or the nearest level (lower on tie).
fn choose_effort(requested: Effort, facts: Option<&Facts>) -> Option<&'static str> {
    let levels = &facts?.effort_levels;
    if levels.is_empty() {
        return None;
    }
    let chosen =
        if levels.contains(&requested) { requested } else { levels.iter().copied().min_by_key(|&l| ((l as i8 - requested as i8).abs(), l))? };
    Some(match chosen {
        Effort::None => "none",
        Effort::Minimal => "minimal",
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::Xhigh => "xhigh",
        Effort::Max => "max",
    })
}

/// Maps `generationConfig.thinkingConfig` to Messages `thinking` and optional `Effort` within model facts (AP§7.1, D9).
fn thinking_config(
    v: Option<&Value>,
    max_tokens: u64,
    facts: Option<&Facts>,
    allow_thinking: bool,
    adj: &mut Vec<Adjustment>,
) -> Result<(Option<Value>, Option<Effort>), ZygoError> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok((None, None)) };
    let tc = v.as_object().ok_or_else(|| bad("generationConfig.thinkingConfig must be an object"))?;
    if let Some(inc) = tc.get("includeThoughts").filter(|v| !v.is_null())
        && !inc.is_boolean()
    {
        return Err(bad("generationConfig.thinkingConfig.includeThoughts must be a boolean"));
    }
    let (raw_budget, effort) = match tc.get("thinkingBudget") {
        None | Some(Value::Null) => match tc.get("thinkingLevel") {
            None | Some(Value::Null) => return Ok((None, None)),
            Some(lvl) => {
                let s = lvl.as_str().ok_or_else(|| bad("generationConfig.thinkingConfig.thinkingLevel must be a string"))?;
                match s.to_ascii_uppercase().as_str() {
                    "NONE" => return Ok((None, None)),
                    "LOW" => (LEVEL_LOW_BUDGET as i64, Some(Effort::Low)),
                    "MEDIUM" => (LEVEL_MEDIUM_BUDGET as i64, Some(Effort::Medium)),
                    "HIGH" => (LEVEL_HIGH_BUDGET as i64, Some(Effort::High)),
                    _ => return Err(bad("generationConfig.thinkingConfig.thinkingLevel must be NONE, LOW, MEDIUM, or HIGH")),
                }
            }
        },
        Some(n) => {
            let b = n
                .as_i64()
                .filter(|&b| b >= -1)
                .ok_or_else(|| bad("generationConfig.thinkingConfig.thinkingBudget must be -1 or a non-negative integer"))?;
            (b, None)
        }
    };
    if raw_budget == 0 {
        return Ok((None, None));
    }
    if !allow_thinking {
        adj.push(Adjustment("thinking_off_missing_block".into()));
        return Ok((None, None));
    }
    if let Some(f) = facts {
        if f.reasoning == Reasoning::None {
            adj.push(Adjustment("thinking_dropped".into()));
            return Ok((None, None));
        }
        if raw_budget == -1 && f.reasoning == Reasoning::Switchable && f.reasoning_default_on == Some(false) {
            return Ok((None, None));
        }
    }
    if max_tokens <= MIN_THINKING_BUDGET {
        adj.push(Adjustment("thinking_dropped".into()));
        return Ok((None, None));
    }
    let cap = max_tokens - 1;
    let budget = if raw_budget == -1 {
        (max_tokens / 2).min(DEFAULT_THINKING_BUDGET).clamp(MIN_THINKING_BUDGET, cap)
    } else {
        let requested = raw_budget as u64;
        let clamped = requested.clamp(MIN_THINKING_BUDGET, cap);
        if clamped != requested {
            adj.push(Adjustment(format!("thinking_budget_clamped:{requested}>{clamped}")));
        }
        clamped
    };
    Ok((Some(json!({"type": "enabled", "budget_tokens": budget})), effort))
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

struct OpenThinking {
    index: u64,
    text: String,
    sig: String,
}

/// Messages SSE → genai `data: {...}\n\n` chunks for one streaming response (AP§7.1).
#[derive(Default)]
pub struct Encoder {
    buf: Vec<u8>,
    data: Option<Vec<u8>>,
    open_text_index: Option<u64>,
    open_call: Option<OpenCall>,
    open_thinking: Option<OpenThinking>,
    target: Option<Target>,
    include_thoughts: bool,
    pending_sig: Option<String>,
    pending_text: Option<String>,
    usage: Usage,
    stop_reason: Option<String>,
    ended: bool,
}

impl Encoder {
    pub fn new() -> Encoder {
        Encoder::default()
    }

    /// Sets the target provider/model used to encode `thoughtSignature` values.
    pub fn with_target(mut self, t: Target) -> Encoder {
        self.target = Some(t);
        self
    }

    /// Controls whether `thinking_delta` text is emitted as `{"text": ..., "thought": true}` parts.
    pub fn with_include_thoughts(mut self, include: bool) -> Encoder {
        self.include_thoughts = include;
        self
    }

    /// Feeds Messages SSE bytes and returns completed genai JSON chunks.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Value> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while !self.ended {
            let Some(i) = rest.iter().position(|&b| b == b'\n') else {
                if !self.check_hold(rest.len(), 0, 0, 0, &mut out) {
                    break;
                }
                self.buf.extend_from_slice(rest);
                break;
            };
            let head = &rest[..i];
            rest = &rest[i + 1..];
            if self.buf.is_empty() {
                self.line(head, &mut out);
            } else if self.check_hold(head.len(), 0, 0, 0, &mut out) {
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
        self.open_thinking = None;
        self.pending_sig = None;
        self.pending_text = None;
    }

    fn check_hold(&mut self, extra_line: usize, extra_data: usize, extra_args: usize, extra_think: usize, out: &mut Vec<Value>) -> bool {
        let line = self.buf.len().saturating_add(extra_line);
        let data = self.data.as_ref().map_or(0, Vec::len).saturating_add(extra_data);
        let args = self.open_call.as_ref().map_or(0, |c| c.args.len()).saturating_add(extra_args);
        let think = self.open_thinking.as_ref().map_or(0, |t| t.text.len().saturating_add(t.sig.len())).saturating_add(extra_think);
        let ok = if extra_args > 0 {
            args <= HOLD_MAX
        } else if extra_think > 0 {
            think <= HOLD_MAX
        } else {
            line.saturating_add(data) <= HOLD_MAX
        };
        if ok {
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
            if !self.check_hold(0, d.len() + usize::from(self.data.is_some()), 0, 0, out) {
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
                self.close_thinking();
                self.close_call(out);
                self.open_text_index = None;
                if let (Some(i), Some(cb)) = (index, v.get("content_block")) {
                    match s(cb, "type").unwrap_or("") {
                        "text" => self.open_text_index = Some(i),
                        "thinking" => {
                            self.flush_pending_text(out);
                            let text = s(cb, "thinking").unwrap_or("").to_owned();
                            let sig = s(cb, "signature").unwrap_or("").to_owned();
                            if !self.check_hold(0, 0, 0, text.len().saturating_add(sig.len()), out) {
                                return;
                            }
                            if self.include_thoughts && !text.is_empty() {
                                out.push(json!({
                                    "candidates": [{
                                        "content": { "role": "model", "parts": [{ "text": text, "thought": true }] },
                                        "index": 0
                                    }]
                                }));
                            }
                            self.open_thinking = Some(OpenThinking { index: i, text, sig });
                        }
                        "redacted_thinking" => {
                            self.flush_pending_text(out);
                            if let Some(data) = s(cb, "data") {
                                self.store_thinking_block(&json!({"type": "redacted_thinking", "data": data}));
                            }
                        }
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
                            if self.pending_sig.is_some() {
                                if let Some(prev) = self.pending_text.replace(text.to_owned()) {
                                    out.push(json!({
                                        "candidates": [{
                                            "content": { "role": "model", "parts": [{ "text": prev }] },
                                            "index": 0
                                        }]
                                    }));
                                }
                            } else {
                                out.push(json!({
                                    "candidates": [{
                                        "content": { "role": "model", "parts": [{ "text": text }] },
                                        "index": 0
                                    }]
                                }));
                            }
                        }
                    }
                    Some("thinking_delta") if self.open_thinking.as_ref().is_some_and(|t| t.index == i) => {
                        let Some(text) = s(delta, "thinking").filter(|t| !t.is_empty()) else { return };
                        if self.check_hold(0, 0, 0, text.len(), out)
                            && let Some(t) = &mut self.open_thinking
                        {
                            t.text.push_str(text);
                            if self.include_thoughts {
                                out.push(json!({
                                    "candidates": [{
                                        "content": { "role": "model", "parts": [{ "text": text, "thought": true }] },
                                        "index": 0
                                    }]
                                }));
                            }
                        }
                    }
                    Some("signature_delta") if self.open_thinking.as_ref().is_some_and(|t| t.index == i) => {
                        let Some(sig) = s(delta, "signature").filter(|p| !p.is_empty()) else { return };
                        if self.check_hold(0, 0, 0, sig.len(), out)
                            && let Some(t) = &mut self.open_thinking
                        {
                            t.sig.push_str(sig);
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
                        if self.check_hold(0, 0, part.len(), 0, out)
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
                if self.open_thinking.as_ref().is_some_and(|t| Some(t.index) == index) {
                    self.close_thinking();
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
                self.close_thinking();
                if self.stop_reason.as_deref() == Some("refusal") {
                    self.open_call = None;
                } else {
                    self.close_call(out);
                }
                self.open_text_index = None;
                let final_parts = self.take_finish_parts();
                out.push(json!({
                    "candidates": [{
                        "content": { "role": "model", "parts": final_parts },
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

    fn store_thinking_block(&mut self, block: &Value) {
        if self.pending_sig.is_some() {
            return;
        }
        if let Some(target) = &self.target {
            let mark = encode_thinking(target, block);
            if mark.len() <= MARK_MAX {
                self.pending_sig = Some(mark);
            }
        }
    }

    fn close_thinking(&mut self) {
        let Some(t) = self.open_thinking.take() else { return };
        if t.text.is_empty() && t.sig.is_empty() {
            return;
        }
        let block = json!({"type": "thinking", "thinking": t.text, "signature": t.sig});
        self.store_thinking_block(&block);
    }

    fn flush_pending_text(&mut self, out: &mut Vec<Value>) {
        if let Some(text) = self.pending_text.take() {
            out.push(json!({
                "candidates": [{
                    "content": { "role": "model", "parts": [{ "text": text }] },
                    "index": 0
                }]
            }));
        }
    }

    fn take_finish_parts(&mut self) -> Vec<Value> {
        match (self.pending_text.take(), self.pending_sig.take()) {
            (Some(text), Some(sig)) => vec![json!({ "text": text, "thoughtSignature": sig })],
            (Some(text), None) => vec![json!({ "text": text })],
            (None, Some(sig)) => vec![json!({ "text": "", "thoughtSignature": sig })],
            (None, None) => Vec::new(),
        }
    }

    fn close_call(&mut self, out: &mut Vec<Value>) {
        let Some(c) = self.open_call.take() else { return };
        self.flush_pending_text(out);
        let args = input_of(Some(&c.args));
        let mut part = Map::new();
        part.insert("functionCall".into(), json!({ "name": c.name, "args": args }));
        if let Some(sig) = self.pending_sig.take() {
            part.insert("thoughtSignature".into(), Value::String(sig));
        }
        out.push(json!({
            "candidates": [{
                "content": { "role": "model", "parts": [Value::Object(part)] },
                "index": 0
            }]
        }));
    }
}

// ---- Messages JSON (or SSE) → genai JSON (AP§7.1) ----

/// A Messages JSON reply as one non-streaming genai JSON reply for `model` and target `t` (AP§7.1).
pub fn response(msg: &Value, model: &str, t: &Target) -> (Value, Vec<Adjustment>) {
    response_with_options(msg, model, t, false)
}

/// Like [`response`], optionally emitting `thinking` text as `{"text": ..., "thought": true}` parts.
pub(crate) fn response_with_options(msg: &Value, _model: &str, t: &Target, include_thoughts: bool) -> (Value, Vec<Adjustment>) {
    let stop = s(msg, "stop_reason");
    let refused = stop == Some("refusal");
    let mut parts: Vec<Value> = Vec::new();
    let mut pending_sig: Option<String> = None;
    let mut first_call_idx: Option<usize> = None;
    let mut last_text_idx: Option<usize> = None;

    for b in msg.get("content").and_then(Value::as_array).into_iter().flatten() {
        match s(b, "type").unwrap_or("") {
            "text" => {
                if let Some(text) = s(b, "text").filter(|x| !x.is_empty()) {
                    last_text_idx = Some(parts.len());
                    parts.push(json!({ "text": text }));
                }
            }
            "thinking" => {
                let text = s(b, "thinking").unwrap_or("");
                let sig = s(b, "signature").unwrap_or("");
                if include_thoughts && !text.is_empty() {
                    parts.push(json!({ "text": text, "thought": true }));
                }
                if pending_sig.is_none() && (!text.is_empty() || !sig.is_empty()) {
                    let block = json!({ "type": "thinking", "thinking": text, "signature": sig });
                    let mark = encode_thinking(t, &block);
                    if mark.len() <= MARK_MAX {
                        pending_sig = Some(mark);
                    }
                }
            }
            "redacted_thinking" => {
                if pending_sig.is_none()
                    && let Some(data) = s(b, "data")
                {
                    let block = json!({ "type": "redacted_thinking", "data": data });
                    let mark = encode_thinking(t, &block);
                    if mark.len() <= MARK_MAX {
                        pending_sig = Some(mark);
                    }
                }
            }
            "tool_use" if !refused => {
                let name = s(b, "name").unwrap_or("");
                let args = b.get("input").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}));
                let idx = parts.len();
                if first_call_idx.is_none() {
                    first_call_idx = Some(idx);
                }
                parts.push(json!({ "functionCall": { "name": name, "args": args } }));
            }
            _ => {}
        }
    }

    if let Some(sig) = pending_sig {
        if let Some(idx) = first_call_idx.or(last_text_idx)
            && let Some(obj) = parts[idx].as_object_mut()
        {
            obj.insert("thoughtSignature".into(), Value::String(sig));
        } else {
            parts.push(json!({ "text": "", "thoughtSignature": sig }));
        }
    }

    let out = json!({
        "candidates": [{
            "content": { "role": "model", "parts": parts },
            "finishReason": finish_reason(stop),
            "index": 0
        }],
        "usageMetadata": usage_metadata(usage_fields(msg.get("usage")))
    });
    (out, Vec::new())
}

enum CollectBlock {
    Text(String),
    Thinking { text: String, sig: String },
    Redacted(String),
    ToolUse { id: String, name: String, input: String, saw_delta: bool },
}

impl CollectBlock {
    fn into_value(self) -> Value {
        match self {
            CollectBlock::Text(text) => json!({ "type": "text", "text": text }),
            CollectBlock::Thinking { text, sig } => json!({ "type": "thinking", "thinking": text, "signature": sig }),
            CollectBlock::Redacted(data) => json!({ "type": "redacted_thinking", "data": data }),
            CollectBlock::ToolUse { id, name, input, .. } => json!({ "type": "tool_use", "id": id, "name": name, "input": input_of(Some(&input)) }),
        }
    }
}

/// Collects a Messages SSE stream into a single Messages JSON object (for `:generateContent` when an upstream ignores `stream: false`).
pub(crate) fn collect_message(sse: &[u8]) -> Result<Value, ZygoError> {
    let bad_stream = || ZygoError::new(StatusCode::BAD_GATEWAY, "zygo_upstream_bad_response", "upstream response could not be translated");
    let too_long = || ZygoError::new(StatusCode::BAD_GATEWAY, "zygo_upstream_bad_response", "upstream event too long");

    let mut data: Option<Vec<u8>> = None;
    let mut usage: Usage = [0; 4];
    let mut stop_reason: Option<String> = None;
    let mut content: Vec<Value> = Vec::new();
    let mut open: Option<(u64, CollectBlock)> = None;
    let mut ended = false;

    let mut dispatch = |raw: &[u8]| -> Result<bool, ZygoError> {
        let v: Value = serde_json::from_slice(raw).map_err(|_| bad_stream())?;
        let index = v.get("index").and_then(Value::as_u64);
        match s(&v, "type").unwrap_or("") {
            "message_start" => {
                usage = usage_fields(v.get("message").and_then(|m| m.get("usage")));
            }
            "content_block_start" => {
                if let Some((_, blk)) = open.take() {
                    content.push(blk.into_value());
                }
                if let (Some(i), Some(cb)) = (index, v.get("content_block")) {
                    let blk = match s(cb, "type").unwrap_or("") {
                        "text" => Some(CollectBlock::Text(s(cb, "text").unwrap_or("").to_owned())),
                        "thinking" => Some(CollectBlock::Thinking {
                            text: s(cb, "thinking").unwrap_or("").to_owned(),
                            sig: s(cb, "signature").unwrap_or("").to_owned(),
                        }),
                        "redacted_thinking" => s(cb, "data").map(|d| CollectBlock::Redacted(d.to_owned())),
                        "tool_use" => Some(CollectBlock::ToolUse {
                            id: s(cb, "id").unwrap_or("").to_owned(),
                            name: s(cb, "name").unwrap_or("").to_owned(),
                            input: cb.get("input").map_or_else(|| "{}".to_owned(), Value::to_string),
                            saw_delta: false,
                        }),
                        _ => None,
                    };
                    if let Some(blk) = blk {
                        open = Some((i, blk));
                    }
                }
            }
            "content_block_delta" => {
                let (Some(i), Some(delta)) = (index, v.get("delta")) else { return Ok(false) };
                if let Some((oi, blk)) = open.as_mut()
                    && *oi == i
                {
                    match (s(delta, "type"), blk) {
                        (Some("text_delta"), CollectBlock::Text(buf)) => {
                            if let Some(t) = s(delta, "text") {
                                if buf.len().saturating_add(t.len()) > HOLD_MAX {
                                    return Err(too_long());
                                }
                                buf.push_str(t);
                            }
                        }
                        (Some("thinking_delta"), CollectBlock::Thinking { text, sig }) => {
                            if let Some(t) = s(delta, "thinking") {
                                if text.len().saturating_add(sig.len()).saturating_add(t.len()) > HOLD_MAX {
                                    return Err(too_long());
                                }
                                text.push_str(t);
                            }
                        }
                        (Some("signature_delta"), CollectBlock::Thinking { text, sig }) => {
                            if let Some(p) = s(delta, "signature") {
                                if text.len().saturating_add(sig.len()).saturating_add(p.len()) > HOLD_MAX {
                                    return Err(too_long());
                                }
                                sig.push_str(p);
                            }
                        }
                        (Some("input_json_delta"), CollectBlock::ToolUse { input, saw_delta, .. }) => {
                            if let Some(p) = s(delta, "partial_json").filter(|p| !p.is_empty()) {
                                if !*saw_delta {
                                    *saw_delta = true;
                                    input.clear();
                                }
                                if input.len().saturating_add(p.len()) > HOLD_MAX {
                                    return Err(too_long());
                                }
                                input.push_str(p);
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                if let Some((oi, _)) = &open
                    && Some(*oi) == index
                    && let Some((_, blk)) = open.take()
                {
                    content.push(blk.into_value());
                }
            }
            "message_delta" => {
                if let Some(r) = v.get("delta").and_then(|d| s(d, "stop_reason")) {
                    stop_reason = Some(r.to_owned());
                }
                for (have, new) in usage.iter_mut().zip(usage_fields(v.get("usage"))) {
                    *have = (*have).max(new);
                }
            }
            "message_stop" => {
                if let Some((_, blk)) = open.take() {
                    content.push(blk.into_value());
                }
                return Ok(true);
            }
            "error" => {
                let e = v.get("error");
                let status = e.and_then(|e| s(e, "type")).map_or(StatusCode::BAD_GATEWAY, error_type_status);
                let message = e.and_then(|e| s(e, "message")).unwrap_or("upstream error");
                return Err(ZygoError::new(status, "zygo_upstream_failed", cut(message)));
            }
            _ => {}
        }
        Ok(false)
    };

    for line in sse.split(|&b| b == b'\n') {
        if ended {
            break;
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            if let Some(d) = data.take() {
                ended = dispatch(&d)?;
            }
        } else if let Some(d) = line.strip_prefix(b"data:") {
            let d = d.strip_prefix(b" ").unwrap_or(d);
            let cur = data.as_ref().map_or(0, Vec::len);
            if cur.saturating_add(d.len()).saturating_add(usize::from(data.is_some())) > HOLD_MAX {
                return Err(too_long());
            }
            match &mut data {
                Some(held) => {
                    held.push(b'\n');
                    held.extend_from_slice(d);
                }
                None => data = Some(d.to_vec()),
            }
        }
    }
    if !ended && let Some(d) = data.take() {
        ended = dispatch(&d)?;
    }
    if !ended {
        return Err(ZygoError::new(StatusCode::BAD_GATEWAY, "zygo_upstream_bad_response", "upstream stream ended early"));
    }

    let mut msg = Map::new();
    msg.insert("type".into(), json!("message"));
    msg.insert("role".into(), json!("assistant"));
    msg.insert("content".into(), Value::Array(content));
    if let Some(r) = stop_reason {
        msg.insert("stop_reason".into(), json!(r));
    }
    msg.insert(
        "usage".into(),
        json!({
            "input_tokens": usage[0],
            "cache_read_input_tokens": usage[1],
            "cache_creation_input_tokens": usage[2],
            "output_tokens": usage[3],
        }),
    );
    Ok(Value::Object(msg))
}
