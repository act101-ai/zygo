//! N5: `POST /genai/v1beta/models/<role>:streamGenerateContent` (AP§7.1, AP§7.2, AP§13.2).
//! Mock upstream on 127.0.0.1; no agent binary, no Google login, no network.

#[path = "support/responses.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;

use http::StatusCode;
use serde_json::{json, Value};
use support::{Harness, MODEL, UPSTREAM_MODEL};
use zygo_config::profile::Profile;
use zygo_config::{CustomRole, Dialect};
use zygo_core::Agent;

fn gateway_fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/agy/gateway").join(format!("{name}.json"));
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();
    v["body"].clone()
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(b)))
}

fn parse_sse_chunks(b: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(b).expect("SSE body is UTF-8");
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let block = block.trim();
        if block.is_empty() {
            continue;
        }
        assert!(block.starts_with("data: "), "expected `data: ` line without event:, got: {block:?}");
        let payload = block.strip_prefix("data: ").unwrap();
        assert!(!payload.contains("\nevent:"), "unexpected event line in chunk: {block:?}");
        out.push(serde_json::from_str(payload).unwrap_or_else(|e| panic!("{e}: {payload}")));
    }
    out
}

fn assert_gemini_error(status: StatusCode, body: &[u8], want_code: u16, want_status: &str) {
    assert_eq!(status.as_u16(), want_code, "body: {}", String::from_utf8_lossy(body));
    let v = json_of(body);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["error"], "{v}");
    let e = &v["error"];
    assert_eq!(e["code"], want_code, "{v}");
    assert_eq!(e["status"], want_status, "{v}");
    assert!(e["message"].as_str().is_some_and(|m| !m.is_empty()), "{v}");
}

fn messages_sse(events: &[(&str, Value)]) -> Vec<u8> {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out.into_bytes()
}

fn text_stream_sse(text_parts: &[&str], input: u64, cached: u64, output: u64) -> Vec<u8> {
    let mut evs = vec![
        (
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": "msg_1",
                    "type": "message",
                    "role": "assistant",
                    "model": UPSTREAM_MODEL,
                    "content": [],
                    "usage": {
                        "input_tokens": input,
                        "cache_read_input_tokens": cached,
                        "cache_creation_input_tokens": 0,
                        "output_tokens": 1
                    }
                }
            }),
        ),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
    ];
    for t in text_parts {
        evs.push(("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": t}})));
    }
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 0})));
    evs.push(("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": output}})));
    evs.push(("message_stop", json!({"type": "message_stop"})));
    messages_sse(&evs)
}

fn tool_call_stream_sse(name: &str, json_chunks: &[&str], input: u64, output: u64) -> Vec<u8> {
    let mut evs = vec![
        (
            "message_start",
            json!({
                "type": "message_start",
                "message": {
                    "id": "msg_2",
                    "type": "message",
                    "role": "assistant",
                    "model": UPSTREAM_MODEL,
                    "content": [],
                    "usage": {"input_tokens": input, "output_tokens": 0}
                }
            }),
        ),
        (
            "content_block_start",
            json!({
                "type": "content_block_start",
                "index": 0,
                "content_block": {"type": "tool_use", "id": "toolu_1", "name": name, "input": {}}
            }),
        ),
    ];
    for c in json_chunks {
        evs.push((
            "content_block_delta",
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": c}}),
        ));
    }
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 0})));
    evs.push(("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": output}})));
    evs.push(("message_stop", json!({"type": "message_stop"})));
    messages_sse(&evs)
}

fn extra_roles_toml() -> String {
    r#"
[[model]]
id = "m-claude-only"
[model.facts]
reasoning = "none"
max_output_tokens = 8192
context_window = 128000
[[model.route]]
provider = "claude"
upstream_model = "up-claude"

[role.claude-only-role]
model = "m-claude-only"
description = "claude only"

[role.lead]
model = "gpt-mock"
description = "lead role"
"#
    .to_string()
}

fn agent_agy() -> Agent {
    "agy".parse::<Agent>().unwrap()
}

#[test]
fn text_fixture_round_trips_with_lowercased_schema_usage_and_no_labels() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    h.reply_with(200, "text/event-stream", text_stream_sse(&["Hello ", "world!"], 100, 25, 12));

    let req = gateway_fixture("gateway-genai-text");
    let (s, hd, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert!(hd["content-type"].to_str().unwrap().starts_with("text/event-stream"));

    // Upstream received Messages form without `?alt=sse` and without `labels`.
    let paths = h.upstream_paths();
    assert_eq!(paths, ["/v1/messages"]);
    let up_hd = &h.upstream_headers()[0];
    assert!(up_hd.contains_key("anthropic-version"), "missing anthropic-version header");

    let sent = &h.upstream_bodies()[0];
    assert_eq!(sent["model"], UPSTREAM_MODEL);
    assert_eq!(sent["system"], "You are a helpful coding assistant.");
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["max_tokens"], 4096);
    assert!(sent.get("labels").is_none(), "labels must not be sent upstream: {sent}");

    let msgs = sent["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["role"], "user");
    assert!(msgs[0]["content"][0]["text"].as_str().unwrap().contains("say hello"));

    // Tool declarations kept (minus `search_web`, AP§7.5) and schema type names lowercased recursively.
    let tools = sent["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert!(tools.iter().all(|t| t["name"] != "search_web"));
    assert!(hd.get("x-zygo-adjustments").and_then(|v| v.to_str().ok()).is_some_and(|a| a.contains("tool_removed:search_web")));
    let read_file = tools.iter().find(|t| t["name"] == "read_file").unwrap();
    assert_eq!(read_file["input_schema"]["type"], "object");
    assert_eq!(read_file["input_schema"]["properties"]["Path"]["type"], "string");
    assert_eq!(read_file["input_schema"]["properties"]["StartLine"]["type"], "integer");
    let call_mcp = tools.iter().find(|t| t["name"] == "call_mcp_tool").unwrap();
    assert_eq!(call_mcp["input_schema"]["properties"]["Arguments"]["type"], "object");

    // Client received genai SSE chunks with text parts, finishReason, and usageMetadata.
    let chunks = parse_sse_chunks(&b);
    let texts: String = chunks
        .iter()
        .flat_map(|c| c["candidates"][0]["content"]["parts"].as_array().into_iter().flatten())
        .filter_map(|p| p["text"].as_str())
        .collect();
    assert_eq!(texts, "Hello world!");
    assert_eq!(chunks[0]["candidates"][0]["content"]["role"], "model");

    let last = chunks.last().unwrap();
    assert_eq!(last["candidates"][0]["finishReason"], "STOP");
    assert_eq!(
        last["usageMetadata"],
        json!({
            "promptTokenCount": 125,
            "cachedContentTokenCount": 25,
            "candidatesTokenCount": 12,
            "totalTokenCount": 137
        })
    );

    // Optional `models/` prefix in the route path works identically, and cachedContentTokenCount is omitted when 0.
    h.reply_with(200, "text/event-stream", text_stream_sse(&["ok"], 40, 0, 5));
    let (s, _, b) = h.post("genai/v1beta/models/models/lead:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    let chunks = parse_sse_chunks(&b);
    let last = chunks.last().unwrap();
    assert_eq!(
        last["usageMetadata"],
        json!({
            "promptTokenCount": 40,
            "candidatesTokenCount": 5,
            "totalTokenCount": 45
        })
    );
    assert!(last["usageMetadata"].get("cachedContentTokenCount").is_none());
}

#[test]
fn tool_call_streams_once_complete_and_tool_result_fixture_maps_with_stable_ids() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());

    // First turn: upstream streams a tool call split across JSON deltas.
    h.reply_with(200, "text/event-stream", tool_call_stream_sse("read_file", &["{\"Path\":", "\"/probe/extra/x.txt\"}"], 50, 15));
    let req1 = gateway_fixture("gateway-genai-text");
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req1);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let chunks = parse_sse_chunks(&b);
    let fn_calls: Vec<&Value> = chunks
        .iter()
        .flat_map(|c| c["candidates"][0]["content"]["parts"].as_array().into_iter().flatten())
        .filter(|p| p.get("functionCall").is_some())
        .collect();
    assert_eq!(fn_calls.len(), 1, "functionCall must be emitted once complete: {chunks:?}");
    assert_eq!(fn_calls[0]["functionCall"], json!({"name": "read_file", "args": {"Path": "/probe/extra/x.txt"}}));
    let last = chunks.last().unwrap();
    assert_eq!(last["candidates"][0]["finishReason"], "STOP");
    assert_eq!(last["usageMetadata"]["totalTokenCount"], 65);

    // Second turn: send the shrunk tool-result fixture.
    h.reply_with(200, "text/event-stream", text_stream_sse(&["got it"], 80, 0, 4));
    let req2 = gateway_fixture("gateway-genai-tool-2-result");
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req2);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let sent = &h.upstream_bodies()[1];
    let msgs = sent["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3, "{msgs:?}");
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["content"][0], json!({"type": "tool_use", "id": "call_0", "name": "read_file", "input": {"Path": "/probe/extra/x.txt"}}));
    assert_eq!(msgs[2]["role"], "user");
    assert_eq!(
        msgs[2]["content"][0],
        json!({
            "type": "tool_result",
            "tool_use_id": "call_0",
            "content": "Showing lines 1-1 of 1\nEXTRA-FILE-CONTENT"
        })
    );
}

fn admit(h: &Harness, id: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let hist = "/home/test/.gemini/antigravity-cli";
    let store = zygo_core::resume_transport::ResumeTransportStore::new(dir.path().to_path_buf());
    let key = zygo_core::resume_transport::Key::new("agy", hist, id).unwrap();
    store.record_proxy_mode(&key, Some("work".into())).unwrap();
    h.set_genai_admission(dir.path().to_path_buf(), hist.into());
    dir
}

#[test]
fn equal_history_produces_equal_synthetic_ids() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    let _adm = admit(&h, "conv-ids");
    h.reply_with(200, "text/event-stream", text_stream_sse(&["done"], 10, 0, 2));

    let req = json!({
        "labels": {"root_cascade_id": "conv-ids"},
        "contents": [
            {"role": "user", "parts": [{"text": "check two files"}]},
            {
                "role": "model",
                "parts": [
                    {"functionCall": {"name": "read_file", "args": {"Path": "/a"}}},
                    {"functionCall": {"name": "read_file", "args": {"Path": "/b"}}}
                ]
            },
            {
                "role": "user",
                "parts": [
                    {"functionResponse": {"name": "read_file", "response": {"output": "A"}}},
                    {"functionResponse": {"name": "read_file", "response": {"output": "B"}}}
                ]
            },
            {
                "role": "model",
                "parts": [
                    {"thought": true, "text": "internal thought should drop"},
                    {"functionCall": {"name": "call_mcp_tool", "args": {"ServerName": "s", "ToolName": "t", "Arguments": {}}}}
                ]
            },
            {
                "role": "user",
                "parts": [
                    {"functionResponse": {"name": "call_mcp_tool", "response": {"output": "OK"}}}
                ]
            }
        ],
        "generationConfig": {"maxOutputTokens": 1024, "temperature": 0.25, "topP": 0.9}
    });

    assert_eq!(h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req).0, 200);
    assert_eq!(h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req).0, 200);

    let bodies = h.upstream_bodies();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0]["messages"], bodies[1]["messages"]);
    assert_eq!(bodies[0]["messages"][1]["content"][0]["id"], "call_0");
    assert_eq!(bodies[0]["messages"][1]["content"][1]["id"], "call_1");
    assert_eq!(bodies[0]["messages"][2]["content"][0]["tool_use_id"], "call_0");
    assert_eq!(bodies[0]["messages"][2]["content"][1]["tool_use_id"], "call_1");
    // Thought text was dropped; only the tool_use remains in turn 3.
    assert_eq!(bodies[0]["messages"][3]["content"].as_array().unwrap().len(), 1);
    assert_eq!(bodies[0]["messages"][3]["content"][0]["id"], "call_2");
    assert_eq!(bodies[0]["messages"][4]["content"][0]["tool_use_id"], "call_2");
    // generationConfig mapped cleanly.
    assert_eq!(bodies[0]["max_tokens"], 1024);
    assert_eq!(bodies[0]["temperature"], 0.25);
    assert_eq!(bodies[0]["top_p"], 0.9);
}

#[test]
fn compact_fixture_merges_consecutive_user_turns() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    let _adm = admit(&h, "conv-0001");
    h.reply_with(200, "text/event-stream", text_stream_sse(&["summary"], 30, 0, 10));

    let req = gateway_fixture("gateway-compact");
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let msgs = h.upstream_bodies()[0]["messages"].as_array().unwrap().clone();
    let roles: Vec<&str> = msgs.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant", "user"]);
    let last_content = msgs[4]["content"].as_array().unwrap();
    assert_eq!(last_content.len(), 2);
    assert!(last_content[0]["text"].as_str().unwrap().contains("/compact"));
    assert!(last_content[1]["text"].as_str().unwrap().contains("Summarize the conversation"));
}

#[test]
fn gemini_model_names_catalog_ids_and_unusable_roles_are_refused() {
    let profile = Profile {
        name: "agy-test".into(),
        disabled: vec!["review".into()],
        roles: BTreeMap::from([(
            "custom-ok".to_string(),
            CustomRole { model: MODEL.into(), description: "custom".into(), prompt: "p".into(), writes: false },
        )]),
        ..Default::default()
    };
    // Use `claude-code` here because `agy` keeps `ClientSpec.dialect = None` until N6 (matching genai_models.rs).
    let h = Harness::start_with_profile(Dialect::Anthropic, "claude-code".parse::<Agent>().unwrap(), &extra_roles_toml(), Some(profile));
    h.reply_with(200, "text/event-stream", text_stream_sse(&["hi"], 5, 0, 1));

    let req = gateway_fixture("gateway-genai-text");
    for bad in ["gemini-2.5-pro", "gemini-2.0-flash", MODEL, "claude-only-role", "review", "no-such-role"] {
        let (s, _, b) = h.post(&format!("genai/v1beta/models/{bad}:streamGenerateContent?alt=sse"), &req);
        assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT");
    }
    assert!(h.upstream_paths().is_empty(), "refused models must reach no provider");

    // A usable custom role resolves.
    let (s, _, b) = h.post("genai/v1beta/models/custom-ok:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(h.upstream_paths().len(), 1);
}

#[test]
fn bad_function_response_and_cached_content_return_gemini_400() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    let _adm = admit(&h, "conv-bad");

    let mismatch = json!({
        "labels": {"root_cascade_id": "conv-bad"},
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {"Path": "/x"}}}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "search_web", "response": {"output": "wrong"}}}]}
        ]
    });
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &mismatch);
    assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT");

    let orphan = json!({
        "contents": [
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "orphan"}}}]}
        ]
    });
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &orphan);
    assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT");

    let cached = json!({
        "cachedContent": "cachedContents/abc",
        "contents": [{"role": "user", "parts": [{"text": "hi"}]}]
    });
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &cached);
    assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT");

    let unanswered = json!({
        "labels": {"root_cascade_id": "conv-bad"},
        "contents": [
            {"role": "user", "parts": [{"text": "check two files"}]},
            {
                "role": "model",
                "parts": [
                    {"functionCall": {"name": "read_file", "args": {"Path": "/a"}}},
                    {"functionCall": {"name": "read_file", "args": {"Path": "/b"}}}
                ]
            },
            {
                "role": "user",
                "parts": [
                    {"functionResponse": {"name": "read_file", "response": {"output": "A"}}}
                ]
            },
            {"role": "model", "parts": [{"text": "skipping second result"}]},
            {"role": "user", "parts": [{"text": "continue"}]}
        ]
    });
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &unanswered);
    assert_gemini_error(s, &b, 400, "INVALID_ARGUMENT");

    assert!(h.upstream_paths().is_empty());
}

#[test]
fn upstream_errors_and_auth_errors_return_gemini_form_with_key_scrubbed() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    let req = gateway_fixture("gateway-genai-text");

    // Auth failure.
    let (s, _, b) = h.post_as("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &[], &req);
    assert_gemini_error(s, &b, 401, "UNAUTHENTICATED");

    // Upstream 429 echoing the provider key.
    let key = h.provider_key().to_string();
    let err_body = json!({"type": "error", "error": {"type": "rate_limit_error", "message": format!("slow down key={key}")}});
    h.reply_with(429, "application/json", serde_json::to_vec(&err_body).unwrap());
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_gemini_error(s, &b, 429, "RESOURCE_EXHAUSTED");
    let msg = json_of(&b)["error"]["message"].as_str().unwrap().to_string();
    assert!(!msg.contains(&key), "provider key leaked: {msg}");
    assert!(msg.contains("[REDACTED]"), "{msg}");

    // Upstream 500 error (after retries if any, mock always returns 500).
    let err_500 = json!({"type": "error", "error": {"type": "api_error", "message": "upstream broke"}});
    h.reply_with(500, "application/json", serde_json::to_vec(&err_500).unwrap());
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_gemini_error(s, &b, 500, "INTERNAL");
}

#[test]
fn redaction_still_applies_on_messages_form() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_roles_toml());
    h.reply_with(200, "text/event-stream", text_stream_sse(&["redacted ok"], 20, 0, 3));

    let secret = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
    let req = json!({
        "systemInstruction": {"parts": [{"text": "You are helpful."}]},
        "contents": [{"role": "user", "parts": [{"text": format!("my key is {secret}")}]}],
        "generationConfig": {"maxOutputTokens": 512}
    });
    let (s, hd, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(hd.get("x-zygo-redacted").and_then(|v| v.to_str().ok()), Some("1"));

    let raw = String::from_utf8_lossy(&h.upstream_raw()[0]).into_owned();
    assert!(!raw.contains(&secret), "secret leaked upstream: {raw}");
}

#[test]
fn openai_chat_upstream_works_through_messages_pivot() {
    let h = Harness::start(Dialect::OpenaiChat, agent_agy(), &extra_roles_toml());
    let chat_json = json!({
        "id": "chatcmpl-1",
        "model": UPSTREAM_MODEL,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "from chat"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 11, "completion_tokens": 4, "total_tokens": 15}
    });
    h.reply_with(200, "application/json", serde_json::to_vec(&chat_json).unwrap());

    let req = gateway_fixture("gateway-genai-text");
    let (s, _, b) = h.post("genai/v1beta/models/lead:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(h.upstream_paths(), ["/v1/chat/completions"]);

    let chunks = parse_sse_chunks(&b);
    assert_eq!(chunks[0]["candidates"][0]["content"]["parts"][0]["text"], "from chat");
    let last = chunks.last().unwrap();
    assert_eq!(last["candidates"][0]["finishReason"], "STOP");
    assert_eq!(last["usageMetadata"]["promptTokenCount"], 11);
    assert_eq!(last["usageMetadata"]["candidatesTokenCount"], 4);
    assert_eq!(last["usageMetadata"]["totalTokenCount"], 15);
}
