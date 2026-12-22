//! N8: `:generateContent` non-streaming genai route, `search_web` removal, and `googleSearch` refusal (AP§7.1, AP§7.5, AP§13.2).
//! Mock upstream on 127.0.0.1; no agent binary, no Google login, no network.

#[path = "support/responses.rs"]
mod support;

use std::path::PathBuf;

use http::header::CONTENT_TYPE;
use http::StatusCode;
use serde_json::{json, Value};
use support::{Harness, PROVIDER, UPSTREAM_MODEL};
use zygo_config::Dialect;
use zygo_core::Agent;
use zygo_proxy::translate::genai_client;
use zygo_proxy::translate::reasoning::{decode_thinking, encode_thinking};
use zygo_proxy::translate::Target;

const STREAM_PATH: &str = "genai/v1beta/models/code:streamGenerateContent";
const GENERATE_PATH: &str = "genai/v1beta/models/code:generateContent";
const WEB_SEARCH_ERROR: &str = "zygo: web search is not available with a profile";

fn agent_agy() -> Agent {
    "agy".parse::<Agent>().unwrap()
}

fn gateway_fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/agy/gateway").join(format!("{name}.json"));
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();
    v["body"].clone()
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(b)))
}

fn assert_gemini_error(status: StatusCode, body: &[u8], want_code: u16, want_status: &str, want_message: Option<&str>) {
    assert_eq!(status.as_u16(), want_code, "body: {}", String::from_utf8_lossy(body));
    let v = json_of(body);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["error"], "{v}");
    let e = &v["error"];
    assert_eq!(e["code"], want_code, "{v}");
    assert_eq!(e["status"], want_status, "{v}");
    match want_message {
        Some(m) => assert_eq!(e["message"], m, "{v}"),
        None => assert!(e["message"].as_str().is_some_and(|m| !m.is_empty()), "{v}"),
    }
}

fn messages_json(content: Value, stop_reason: &str, input: u64, cached: u64, output: u64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": "msg_small",
        "type": "message",
        "role": "assistant",
        "model": UPSTREAM_MODEL,
        "content": content,
        "stop_reason": stop_reason,
        "usage": {
            "input_tokens": input,
            "cache_read_input_tokens": cached,
            "cache_creation_input_tokens": 0,
            "output_tokens": output
        }
    }))
    .unwrap()
}

fn messages_sse(events: &[(&str, Value)]) -> Vec<u8> {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out.into_bytes()
}

fn simple_request(tools: Value) -> Value {
    json!({
        "contents": [{"role": "user", "parts": [{"text": "hello"}]}],
        "tools": tools
    })
}

#[test]
fn generate_content_answers_title_fixture_without_stream() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    h.reply_with(200, "application/json", messages_json(json!([{"type": "text", "text": "Interactive Hello"}]), "end_turn", 40, 12, 3));

    let req = gateway_fixture("gateway-title");
    let (s, hdrs, b) = h.post(GENERATE_PATH, &req);
    assert_eq!(s, StatusCode::OK, "body: {}", String::from_utf8_lossy(&b));
    let ct = hdrs.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    assert!(ct.starts_with("application/json"), "expected application/json, got {ct}");

    let body_str = std::str::from_utf8(&b).expect("UTF-8 JSON");
    assert!(!body_str.starts_with("data:"), "expected plain JSON, not SSE: {body_str}");
    let v = json_of(&b);
    assert_eq!(v["candidates"][0]["content"]["role"], "model");
    assert_eq!(v["candidates"][0]["content"]["parts"], json!([{"text": "Interactive Hello"}]));
    assert_eq!(v["candidates"][0]["finishReason"], "STOP");
    assert_eq!(
        v["usageMetadata"],
        json!({
            "promptTokenCount": 52,
            "cachedContentTokenCount": 12,
            "candidatesTokenCount": 3,
            "totalTokenCount": 55
        })
    );

    let got = h.upstream_bodies().pop().expect("upstream body");
    assert_eq!(got["stream"], json!(false));
    assert_eq!(got["system"], "Generate a short title for the user request.");
    assert!(got.get("labels").is_none());
}

#[test]
fn generate_content_collects_upstream_sse_into_json_response() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    let sse = messages_sse(&[
        (
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": "msg_sse",
                    "type": "message",
                    "role": "assistant",
                    "model": UPSTREAM_MODEL,
                    "content": [],
                    "usage": {"input_tokens": 20, "cache_read_input_tokens": 5, "cache_creation_input_tokens": 0, "output_tokens": 1}
                }
            }),
        ),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Short "}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Title"}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 2}})),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    h.reply_with(200, "text/event-stream", sse);

    let req = gateway_fixture("gateway-title");
    let (s, hdrs, b) = h.post(GENERATE_PATH, &req);
    assert_eq!(s, StatusCode::OK, "body: {}", String::from_utf8_lossy(&b));
    let ct = hdrs.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    assert!(ct.starts_with("application/json"), "expected application/json, got {ct}");

    let v = json_of(&b);
    assert_eq!(v["candidates"][0]["content"]["parts"], json!([{"text": "Short Title"}]));
    assert_eq!(v["candidates"][0]["finishReason"], "STOP");
    assert_eq!(v["usageMetadata"]["promptTokenCount"], 25);
    assert_eq!(v["usageMetadata"]["cachedContentTokenCount"], 5);
    assert_eq!(v["usageMetadata"]["candidatesTokenCount"], 2);
    assert_eq!(v["usageMetadata"]["totalTokenCount"], 27);
}

#[test]
fn generate_content_uses_gemini_errors_for_upstream_unknown_model_and_auth() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    h.reply_with(429, "application/json", br#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#.to_vec());

    let req = gateway_fixture("gateway-title");
    let (s, _, b) = h.post(GENERATE_PATH, &req);
    assert_gemini_error(s, &b, 429, "RESOURCE_EXHAUSTED", Some("slow down"));

    let (s, _, b) = h.post("genai/v1beta/models/not-a-role:generateContent", &req);
    assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT", Some("unknown model name"));

    let (s, _, b) = h.post_as(GENERATE_PATH, &[("authorization", "Bearer wrong-token"), ("x-zygo-session", h.session_id())], &req);
    assert_gemini_error(s, &b, 401, "UNAUTHENTICATED", None);
}

#[test]
fn search_web_is_removed_with_adjustment_on_both_routes() {
    for (path, is_stream) in [(STREAM_PATH, true), (GENERATE_PATH, false)] {
        let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
        if is_stream {
            let sse = messages_sse(&[
                (
                    "message_start",
                    json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant", "content": [], "usage": {"input_tokens": 5, "output_tokens": 1}}}),
                ),
                ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
                ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ok"}})),
                ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
                ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}})),
                ("message_stop", json!({"type": "message_stop"})),
            ]);
            h.reply_with(200, "text/event-stream", sse);
        } else {
            h.reply_with(200, "application/json", messages_json(json!([{"type": "text", "text": "ok"}]), "end_turn", 5, 0, 1));
        }

        // Mixed with another tool: only search_web is stripped.
        let req = simple_request(json!([{
            "functionDeclarations": [
                {"name": "read_file", "description": "Read a file", "parameters": {"type": "OBJECT", "properties": {"Path": {"type": "STRING"}}}},
                {"name": "search_web", "description": "Search the web", "parameters": {"type": "OBJECT", "properties": {"query": {"type": "STRING"}}}}
            ]
        }]));
        let (s, hdrs, b) = h.post(path, &req);
        assert_eq!(s, StatusCode::OK, "path={path} body={}", String::from_utf8_lossy(&b));
        let adj = hdrs.get("x-zygo-adjustments").and_then(|v| v.to_str().ok()).unwrap_or("");
        assert!(adj.split(',').any(|c| c == "tool_removed:search_web"), "path={path} missing adjustment in {adj:?}");
        let sent = h.upstream_bodies().pop().expect("upstream body");
        let tools = sent["tools"].as_array().expect("tools should remain with read_file");
        assert_eq!(tools.len(), 1, "path={path} tools={tools:?}");
        assert_eq!(tools[0]["name"], "read_file");

        // Only search_web: `tools` key is omitted completely.
        let only_search = simple_request(json!([{
            "functionDeclarations": [
                {"name": "search_web", "description": "Search the web", "parameters": {"type": "OBJECT", "properties": {}}}
            ]
        }]));
        let (s, hdrs, b) = h.post(path, &only_search);
        assert_eq!(s, StatusCode::OK, "path={path} body={}", String::from_utf8_lossy(&b));
        let adj = hdrs.get("x-zygo-adjustments").and_then(|v| v.to_str().ok()).unwrap_or("");
        assert!(adj.split(',').any(|c| c == "tool_removed:search_web"), "path={path} missing adjustment in {adj:?}");
        let sent = h.upstream_bodies().pop().expect("upstream body");
        assert!(sent.get("tools").is_none(), "path={path} expected tools omitted, got {sent}");
    }
}

#[test]
fn google_search_returns_501_and_reaches_no_provider_on_both_routes() {
    for path in [STREAM_PATH, GENERATE_PATH] {
        for tool_key in ["googleSearch", "google_search"] {
            let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
            let req = simple_request(json!([{ (tool_key): {} }]));
            let (s, _, b) = h.post(path, &req);
            assert_gemini_error(s, &b, 501, "UNIMPLEMENTED", Some(WEB_SEARCH_ERROR));
            assert!(h.upstream_paths().is_empty(), "path={path} key={tool_key} unexpectedly reached provider");
        }
    }
}

#[test]
fn response_unit_covers_text_tool_use_thinking_usage_and_finish_reason() {
    let target = Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() };

    // Text + usageMetadata (with cachedContentTokenCount) + finishReason STOP.
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "text", "text": "Hello"}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 10, "cache_read_input_tokens": 4, "cache_creation_input_tokens": 2, "output_tokens": 5}
    });
    let (out, adj) = genai_client::response(&msg, "code", &target);
    assert!(adj.is_empty());
    assert_eq!(out["candidates"][0]["content"]["role"], "model");
    assert_eq!(out["candidates"][0]["content"]["parts"], json!([{"text": "Hello"}]));
    assert_eq!(out["candidates"][0]["finishReason"], "STOP");
    assert_eq!(
        out["usageMetadata"],
        json!({
            "promptTokenCount": 16,
            "cachedContentTokenCount": 4,
            "candidatesTokenCount": 5,
            "totalTokenCount": 21
        })
    );

    // Thinking + multiple text parts: thoughtSignature attaches to the LAST text part; thought text hidden by default.
    let think_block = json!({"type": "thinking", "thinking": "plan carefully", "signature": "sig-123"});
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [think_block.clone(), {"type": "text", "text": "part 1"}, {"type": "text", "text": "part 2"}],
        "stop_reason": "max_tokens",
        "usage": {"input_tokens": 7, "output_tokens": 8}
    });
    let (out, _) = genai_client::response(&msg, "code", &target);
    let parts = out["candidates"][0]["content"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0], json!({"text": "part 1"}));
    assert_eq!(parts[1]["text"], "part 2");
    let sig = parts[1]["thoughtSignature"].as_str().expect("thoughtSignature on last text part");
    assert_eq!(decode_thinking(sig, &target), Some(think_block));
    assert_eq!(out["candidates"][0]["finishReason"], "MAX_TOKENS");
    assert!(out["usageMetadata"].get("cachedContentTokenCount").is_none());

    // Thinking + text + two tool calls: thoughtSignature attaches to the FIRST functionCall part.
    let think_block = json!({"type": "thinking", "thinking": "call tool", "signature": "sig-tool"});
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [
            think_block.clone(),
            {"type": "text", "text": "checking"},
            {"type": "tool_use", "id": "t1", "name": "read_file", "input": {"Path": "/a"}},
            {"type": "tool_use", "id": "t2", "name": "list_dir", "input": {"Dir": "/"}}
        ],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 1, "output_tokens": 2}
    });
    let (out, _) = genai_client::response(&msg, "code", &target);
    let parts = out["candidates"][0]["content"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], json!({"text": "checking"}));
    assert_eq!(parts[1]["functionCall"], json!({"name": "read_file", "args": {"Path": "/a"}}));
    assert_eq!(parts[1]["thoughtSignature"], encode_thinking(&target, &think_block));
    assert_eq!(parts[2], json!({"functionCall": {"name": "list_dir", "args": {"Dir": "/"}}}));
    assert_eq!(out["candidates"][0]["finishReason"], "STOP");

    // Thinking-only message: emits empty text part carrying thoughtSignature.
    let redacted = json!({"type": "redacted_thinking", "data": "opaque"});
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [redacted.clone()],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 1, "output_tokens": 1}
    });
    let (out, _) = genai_client::response(&msg, "code", &target);
    let parts = out["candidates"][0]["content"]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0]["text"], "");
    assert_eq!(parts[0]["thoughtSignature"], encode_thinking(&target, &redacted));

    // Refusal drops tool_use and maps finishReason to SAFETY.
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "tool_use", "id": "t1", "name": "bad", "input": {}}],
        "stop_reason": "refusal",
        "usage": {"input_tokens": 1, "output_tokens": 1}
    });
    let (out, _) = genai_client::response(&msg, "code", &target);
    assert_eq!(out["candidates"][0]["content"]["parts"], json!([]));
    assert_eq!(out["candidates"][0]["finishReason"], "SAFETY");

    // Unknown stop_reason maps to OTHER.
    let msg = json!({
        "type": "message",
        "role": "assistant",
        "content": [{"type": "text", "text": "x"}],
        "stop_reason": "mystery",
        "usage": {"input_tokens": 1, "output_tokens": 1}
    });
    let (out, _) = genai_client::response(&msg, "code", &target);
    assert_eq!(out["candidates"][0]["finishReason"], "OTHER");
}
