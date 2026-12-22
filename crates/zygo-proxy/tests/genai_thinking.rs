//! N7: thinking config and thoughtSignature round trips on the genai route (AP§7.1, AP-G5).
//! Mock upstream on 127.0.0.1; no agent binary, no Google login, no network.

#[path = "support/responses.rs"]
mod support;

use http::StatusCode;
use serde_json::{json, Value};
use support::{Harness, MAX_OUTPUT, PROVIDER, UPSTREAM_MODEL};
use zygo_config::{Dialect, Facts, Reasoning, StructuredOutput};
use zygo_core::Agent;
use zygo_proxy::translate::genai_client::{self, Encoder};
use zygo_proxy::translate::reasoning::{decode_thinking, encode_thinking, MARK_MAX};
use zygo_proxy::translate::Target;

fn agent_agy() -> Agent {
    "agy".parse::<Agent>().unwrap()
}

fn extra_models_toml() -> String {
    r#"
[[model]]
id = "no-think-model"
[model.facts]
reasoning = "none"
max_output_tokens = 8192
context_window = 128000
sampling = true
vision = true
structured_output = "none"
forced_tool_choice = true
[[model.route]]
provider = "p-rs"
upstream_model = "up-no-think"

[role.no-think]
model = "no-think-model"
description = "model without reasoning"

[[model]]
id = "small-model"
[model.facts]
reasoning = "switchable"
reasoning_default_on = false
max_output_tokens = 4096
context_window = 128000
sampling = true
vision = true
structured_output = "none"
forced_tool_choice = true
[[model.route]]
provider = "p-rs"
upstream_model = "up-small"

[role.small]
model = "small-model"
description = "switchable reasoning default off"

[[model]]
id = "tiny-model"
[model.facts]
reasoning = "always"
max_output_tokens = 1024
context_window = 128000
sampling = true
vision = true
structured_output = "none"
forced_tool_choice = true
[[model.route]]
provider = "p-rs"
upstream_model = "up-tiny"

[role.tiny]
model = "tiny-model"
description = "model whose max output cannot fit thinking"
"#
    .to_string()
}

fn parse_sse_chunks(b: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(b).expect("SSE body is UTF-8");
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let block = block.trim();
        if block.is_empty() {
            continue;
        }
        let payload = block.strip_prefix("data: ").unwrap_or_else(|| panic!("expected data: line, got: {block:?}"));
        out.push(serde_json::from_str(payload).unwrap_or_else(|e| panic!("{e}: {payload}")));
    }
    out
}

fn all_parts(chunks: &[Value]) -> Vec<Value> {
    chunks.iter().flat_map(|c| c["candidates"][0]["content"]["parts"].as_array().into_iter().flatten()).cloned().collect()
}

fn messages_sse(events: &[(&str, Value)]) -> Vec<u8> {
    let mut out = String::new();
    for (name, data) in events {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out.into_bytes()
}

fn msg_start() -> (&'static str, Value) {
    (
        "message_start",
        json!({
            "type": "message_start",
            "message": {
                "id": "msg_think",
                "type": "message",
                "role": "assistant",
                "model": UPSTREAM_MODEL,
                "content": [],
                "usage": {"input_tokens": 20, "output_tokens": 0}
            }
        }),
    )
}

fn msg_end(stop_reason: &str, output_tokens: u64) -> Vec<(&'static str, Value)> {
    vec![
        ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": stop_reason}, "usage": {"output_tokens": output_tokens}})),
        ("message_stop", json!({"type": "message_stop"})),
    ]
}

fn thinking_and_two_calls_sse(think_chunks: &[&str], sig_chunks: &[&str], preface_text: &str) -> Vec<u8> {
    let mut evs = vec![
        msg_start(),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
        ),
    ];
    for t in think_chunks {
        evs.push(("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": t}})));
    }
    for s in sig_chunks {
        evs.push(("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": s}})));
    }
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 0})));
    evs.push(("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})));
    evs.push(("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": preface_text}})));
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 1})));
    evs.push((
        "content_block_start",
        json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "tu_1", "name": "read_file", "input": {}}}),
    ));
    evs.push((
        "content_block_delta",
        json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"Path\":\"/a\"}"}}),
    ));
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 2})));
    evs.push((
        "content_block_start",
        json!({"type": "content_block_start", "index": 3, "content_block": {"type": "tool_use", "id": "tu_2", "name": "read_file", "input": {}}}),
    ));
    evs.push((
        "content_block_delta",
        json!({"type": "content_block_delta", "index": 3, "delta": {"type": "input_json_delta", "partial_json": "{\"Path\":\"/b\"}"}}),
    ));
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 3})));
    evs.extend(msg_end("tool_use", 25));
    messages_sse(&evs)
}

fn thinking_and_text_sse(think: &str, sig: &str, text_parts: &[&str]) -> Vec<u8> {
    let mut evs = vec![
        msg_start(),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
        ),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": think}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": sig}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
    ];
    for t in text_parts {
        evs.push(("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": t}})));
    }
    evs.push(("content_block_stop", json!({"type": "content_block_stop", "index": 1})));
    evs.extend(msg_end("end_turn", 18));
    messages_sse(&evs)
}

fn simple_text_sse(text: &str) -> Vec<u8> {
    let mut evs = vec![
        msg_start(),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
    ];
    evs.extend(msg_end("end_turn", 5));
    messages_sse(&evs)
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
fn thinking_round_trips_on_first_function_call_for_same_model() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());
    let _adm = admit(&h, "conv-think-call");
    h.reply_with(200, "text/event-stream", thinking_and_two_calls_sse(&["step 1 ", "step 2"], &["sig_", "abc"], "Checking files."));

    let req1 = json!({
        "labels": {"root_cascade_id": "conv-think-call"},
        "contents": [{"role": "user", "parts": [{"text": "read two files"}]}],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 2048}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req1);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let sent1 = &h.upstream_bodies()[0];
    assert_eq!(sent1["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));

    let chunks = parse_sse_chunks(&b);
    let parts = all_parts(&chunks);

    // Thought deltas emitted because includeThoughts: true.
    let thought_text: String = parts.iter().filter(|p| p.get("thought") == Some(&json!(true))).filter_map(|p| p["text"].as_str()).collect();
    assert_eq!(thought_text, "step 1 step 2", "parts: {parts:?}");

    // Preface text has no thoughtSignature; first functionCall has it; second does not.
    let text_part = parts.iter().find(|p| p.get("text") == Some(&json!("Checking files."))).unwrap();
    assert!(text_part.get("thoughtSignature").is_none(), "preface text must not carry sig: {text_part}");

    let fn_parts: Vec<&Value> = parts.iter().filter(|p| p.get("functionCall").is_some()).collect();
    assert_eq!(fn_parts.len(), 2, "parts: {parts:?}");
    let sig = fn_parts[0]["thoughtSignature"].as_str().expect("first functionCall must carry thoughtSignature");
    assert!(fn_parts[1].get("thoughtSignature").is_none(), "second functionCall must not carry sig");

    // Verify encoded mark decodes for this provider & model.
    let target = Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() };
    let decoded = decode_thinking(sig, &target).expect("thoughtSignature must decode for same Target");
    assert_eq!(decoded, json!({"type": "thinking", "thinking": "step 1 step 2", "signature": "sig_abc"}));

    // Second request sends thoughtSignature back (and omits raw thought text, per F19).
    h.reply_with(200, "text/event-stream", simple_text_sse("done"));
    let req2 = json!({
        "labels": {"root_cascade_id": "conv-think-call"},
        "contents": [
            {"role": "user", "parts": [{"text": "read two files"}]},
            {
                "role": "model",
                "parts": [
                    {"text": "Checking files."},
                    {"functionCall": {"name": "read_file", "args": {"Path": "/a"}}, "thoughtSignature": sig},
                    {"functionCall": {"name": "read_file", "args": {"Path": "/b"}}}
                ]
            },
            {
                "role": "user",
                "parts": [
                    {"functionResponse": {"name": "read_file", "response": {"output": "A"}}},
                    {"functionResponse": {"name": "read_file", "response": {"output": "B"}}}
                ]
            }
        ],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 2048}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req2);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let sent2 = &h.upstream_bodies()[1];
    assert_eq!(sent2["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
    let assistant = sent2["messages"][1]["content"].as_array().unwrap();
    assert_eq!(assistant.len(), 4, "assistant content: {assistant:?}");
    assert_eq!(assistant[0], json!({"type": "text", "text": "Checking files."}));
    assert_eq!(assistant[1], json!({"type": "thinking", "thinking": "step 1 step 2", "signature": "sig_abc"}));
    assert_eq!(assistant[2]["type"], "tool_use");
    assert_eq!(assistant[2]["id"], "call_0");
    assert_eq!(assistant[3]["type"], "tool_use");
    assert_eq!(assistant[3]["id"], "call_1");
}

#[test]
fn thinking_attaches_to_last_text_part_when_no_call_and_round_trips() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());
    let _adm = admit(&h, "conv-think-text");
    h.reply_with(200, "text/event-stream", thinking_and_text_sse("plan first", "sig_text", &["Hello ", "world!"]));

    let req1 = json!({
        "labels": {"root_cascade_id": "conv-think-text"},
        "contents": [{"role": "user", "parts": [{"text": "greet"}]}],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 1500}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req1);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let parts = all_parts(&parse_sse_chunks(&b));
    let text_parts: Vec<&Value> = parts.iter().filter(|p| p.get("text").is_some() && p.get("thought") != Some(&json!(true))).collect();
    assert_eq!(text_parts.len(), 2, "parts: {parts:?}");
    assert_eq!(text_parts[0]["text"], "Hello ");
    assert!(text_parts[0].get("thoughtSignature").is_none(), "earlier text part must not carry sig");
    assert_eq!(text_parts[1]["text"], "world!");
    let sig = text_parts[1]["thoughtSignature"].as_str().expect("last text part must carry thoughtSignature");

    // Next turn returns thoughtSignature on the text part; decoded thinking precedes that text block.
    h.reply_with(200, "text/event-stream", simple_text_sse("again"));
    let req2 = json!({
        "labels": {"root_cascade_id": "conv-think-text"},
        "contents": [
            {"role": "user", "parts": [{"text": "greet"}]},
            {"role": "model", "parts": [{"text": "Hello world!", "thoughtSignature": sig}]},
            {"role": "user", "parts": [{"text": "more"}]}
        ],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 1500}}
    });
    assert_eq!(h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req2).0, 200);
    let assistant = h.upstream_bodies()[1]["messages"][1]["content"].as_array().unwrap().clone();
    assert_eq!(assistant.len(), 2, "{assistant:?}");
    assert_eq!(assistant[0], json!({"type": "thinking", "thinking": "plan first", "signature": "sig_text"}));
    assert_eq!(assistant[1], json!({"type": "text", "text": "Hello world!"}));
}

#[test]
fn thought_signature_for_another_model_or_provider_or_invalid_is_dropped() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());
    let _adm = admit(&h, "conv-drop-sig");
    h.reply_with(200, "text/event-stream", simple_text_sse("ok"));

    let block = json!({"type": "thinking", "thinking": "secret", "signature": "s1"});
    let other_model_sig = encode_thinking(&Target { provider: PROVIDER.into(), upstream_model: "other-model".into() }, &block);
    let other_provider_sig = encode_thinking(&Target { provider: "other-provider".into(), upstream_model: UPSTREAM_MODEL.into() }, &block);
    let same_target_sig = encode_thinking(&Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() }, &block);

    let req = json!({
        "labels": {"root_cascade_id": "conv-drop-sig"},
        "contents": [
            {"role": "user", "parts": [{"text": "hi"}]},
            {
                "role": "model",
                "parts": [
                    {"text": "a", "thoughtSignature": other_model_sig},
                    {"text": "b", "thoughtSignature": other_provider_sig},
                    {"text": "c", "thoughtSignature": "not-valid-base64"},
                    {"text": "d", "thoughtSignature": same_target_sig},
                    {"text": "e", "thoughtSignature": same_target_sig}
                ]
            },
            {"role": "user", "parts": [{"text": "next"}]}
        ],
        "generationConfig": {"thinkingConfig": {"thinkingBudget": 1024}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));

    let assistant = h.upstream_bodies()[0]["messages"][1]["content"].as_array().unwrap().clone();
    // Only the single valid block for same target survives (no duplicate for part "e").
    let thinking_blocks: Vec<&Value> = assistant.iter().filter(|b| b["type"] == "thinking").collect();
    assert_eq!(thinking_blocks.len(), 1, "assistant: {assistant:?}");
    assert_eq!(thinking_blocks[0], &block);
    // And it sits immediately before "d".
    let d_pos = assistant.iter().position(|b| b["text"] == "d").unwrap();
    assert_eq!(assistant[d_pos - 1], block);
}

#[test]
fn thinking_is_turned_off_when_last_model_tool_turn_lacks_valid_block() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());
    let _adm = admit(&h, "conv-think-off");
    h.reply_with(200, "text/event-stream", simple_text_sse("ok"));

    let block = json!({"type": "thinking", "thinking": "t", "signature": "s"});
    let wrong_model_sig = encode_thinking(&Target { provider: PROVIDER.into(), upstream_model: "other-model".into() }, &block);

    // Case 1: no thoughtSignature on last model tool turn.
    let no_sig = json!({
        "labels": {"root_cascade_id": "conv-think-off"},
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {"Path": "/a"}}}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "ok"}}}]}
        ],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 2048}}
    });
    assert_eq!(h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &no_sig).0, 200);
    assert!(h.upstream_bodies()[0].get("thinking").is_none(), "thinking must be off when tool turn has no signature");

    // Case 2: thoughtSignature for another model gets dropped, so last model tool turn has no valid thinking block.
    let bad_sig = json!({
        "labels": {"root_cascade_id": "conv-think-off"},
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {"Path": "/a"}}, "thoughtSignature": wrong_model_sig}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "ok"}}}]}
        ],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 2048}}
    });
    assert_eq!(h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &bad_sig).0, 200);
    assert!(h.upstream_bodies()[1].get("thinking").is_none(), "thinking must be off when tool turn signature is dropped");

    // Case 3: earlier tool turn lacked thinking, but last model turn is text-only -> thinking stays ON.
    let last_text = json!({
        "labels": {"root_cascade_id": "conv-think-off"},
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {"Path": "/a"}}}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "ok"}}}]},
            {"role": "model", "parts": [{"text": "done"}]},
            {"role": "user", "parts": [{"text": "next"}]}
        ],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingBudget": 2048}}
    });
    assert_eq!(h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &last_text).0, 200);
    assert_eq!(h.upstream_bodies()[2]["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
}

#[test]
fn include_thoughts_controls_thought_parts_while_keeping_signature() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());

    // includeThoughts: false -> no thought: true part, thoughtSignature still present.
    h.reply_with(200, "text/event-stream", thinking_and_text_sse("hidden reasoning", "sig_hid", &["answer"]));
    let req_false = json!({
        "contents": [{"role": "user", "parts": [{"text": "q"}]}],
        "generationConfig": {"thinkingConfig": {"includeThoughts": false, "thinkingBudget": 1024}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req_false);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    let parts = all_parts(&parse_sse_chunks(&b));
    assert!(parts.iter().all(|p| p.get("thought") != Some(&json!(true))), "thought text leaked: {parts:?}");
    let ans = parts.iter().find(|p| p.get("text") == Some(&json!("answer"))).unwrap();
    let sig = ans["thoughtSignature"].as_str().expect("thoughtSignature must still be returned");
    let target = Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() };
    assert_eq!(decode_thinking(sig, &target).unwrap()["thinking"], "hidden reasoning");

    // includeThoughts absent -> no thought: true part, thoughtSignature still present.
    h.reply_with(200, "text/event-stream", thinking_and_text_sse("also hidden", "sig_hid2", &["reply"]));
    let req_absent = json!({
        "contents": [{"role": "user", "parts": [{"text": "q"}]}],
        "generationConfig": {"thinkingConfig": {"thinkingBudget": 1024}}
    });
    let (s, _, b) = h.post("genai/v1beta/models/code:streamGenerateContent?alt=sse", &req_absent);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    let parts = all_parts(&parse_sse_chunks(&b));
    assert!(parts.iter().all(|p| p.get("thought") != Some(&json!(true))), "thought text leaked: {parts:?}");
    let rep = parts.iter().find(|p| p.get("text") == Some(&json!("reply"))).unwrap();
    assert!(rep["thoughtSignature"].as_str().is_some());
}

#[test]
fn thinking_budgets_and_model_facts_limits() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), &extra_models_toml());
    h.reply_with(200, "text/event-stream", simple_text_sse("ok"));

    let post = |role: &str, gen_cfg: Value| {
        let req = json!({
            "contents": [{"role": "user", "parts": [{"text": "q"}]}],
            "generationConfig": gen_cfg
        });
        h.post(&format!("genai/v1beta/models/{role}:streamGenerateContent?alt=sse"), &req)
    };

    // Absent thinkingConfig -> thinking off.
    assert_eq!(post("code", json!({})).0, 200);
    // thinkingBudget: 0 -> thinking off.
    assert_eq!(post("code", json!({"thinkingConfig": {"thinkingBudget": 0}})).0, 200);
    // thinkingBudget: 4096 -> enabled with 4096.
    assert_eq!(post("code", json!({"thinkingConfig": {"thinkingBudget": 4096}})).0, 200);
    // thinkingBudget > max_tokens (MAX_OUTPUT = 32000) -> clamped to MAX_OUTPUT - 1 = 31999.
    assert_eq!(post("code", json!({"thinkingConfig": {"thinkingBudget": 50000}})).0, 200);
    // thinkingBudget > explicit maxOutputTokens -> clamped to maxOutputTokens - 1.
    assert_eq!(post("code", json!({"maxOutputTokens": 4000, "thinkingConfig": {"thinkingBudget": 10000}})).0, 200);
    // thinkingBudget below Anthropic min 1024 -> raised to 1024.
    assert_eq!(post("code", json!({"thinkingConfig": {"thinkingBudget": 256}})).0, 200);
    // thinkingBudget: -1 -> model default (8192 for MAX_OUTPUT = 32000).
    assert_eq!(post("code", json!({"thinkingConfig": {"thinkingBudget": -1}})).0, 200);
    // no-think model (reasoning = none) -> always off even for > 0 and -1.
    assert_eq!(post("no-think", json!({"thinkingConfig": {"thinkingBudget": 2048}})).0, 200);
    assert_eq!(post("no-think", json!({"thinkingConfig": {"thinkingBudget": -1}})).0, 200);
    // switchable model with reasoning_default_on = false -> -1 is off, explicit > 0 is on.
    assert_eq!(post("small", json!({"thinkingConfig": {"thinkingBudget": -1}})).0, 200);
    assert_eq!(post("small", json!({"thinkingConfig": {"thinkingBudget": 2048}})).0, 200);
    // tiny model with max_output_tokens = 1024 -> cannot satisfy 1024 <= budget_tokens < max_tokens, so thinking off.
    assert_eq!(post("tiny", json!({"thinkingConfig": {"thinkingBudget": 2048}})).0, 200);

    let bodies = h.upstream_bodies();
    assert_eq!(bodies.len(), 12);
    assert!(bodies[0].get("thinking").is_none(), "absent: {}", bodies[0]);
    assert!(bodies[1].get("thinking").is_none(), "0: {}", bodies[1]);
    assert_eq!(bodies[2]["thinking"], json!({"type": "enabled", "budget_tokens": 4096}));
    assert_eq!(bodies[3]["max_tokens"], MAX_OUTPUT);
    assert_eq!(bodies[3]["thinking"], json!({"type": "enabled", "budget_tokens": MAX_OUTPUT - 1}));
    assert_eq!(bodies[4]["max_tokens"], 4000);
    assert_eq!(bodies[4]["thinking"], json!({"type": "enabled", "budget_tokens": 3999}));
    assert_eq!(bodies[5]["thinking"], json!({"type": "enabled", "budget_tokens": 1024}));
    assert_eq!(bodies[6]["thinking"], json!({"type": "enabled", "budget_tokens": 8192}));
    assert!(bodies[7].get("thinking").is_none(), "no-think >0: {}", bodies[7]);
    assert!(bodies[8].get("thinking").is_none(), "no-think -1: {}", bodies[8]);
    assert!(bodies[9].get("thinking").is_none(), "small -1: {}", bodies[9]);
    assert_eq!(bodies[10]["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
    assert!(bodies[11].get("thinking").is_none(), "tiny: {}", bodies[11]);

    // Invalid thinkingBudget < -1 -> 400 Gemini error.
    let (s, _, _) = post("code", json!({"thinkingConfig": {"thinkingBudget": -2}}));
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[test]
fn unit_redacted_thinking_and_no_facts_and_mark_max() {
    let target = Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() };

    // redacted_thinking round-trips through Encoder and request.
    let mut enc = Encoder::new().with_target(target.clone()).with_include_thoughts(true);
    let sse = messages_sse(&[
        msg_start(),
        (
            "content_block_start",
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "redacted_thinking", "data": "opaque_data"}}),
        ),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "ok"}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 1})),
        ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}})),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    let mut chunks = enc.push(&sse);
    chunks.extend(enc.finish());
    let parts = all_parts(&chunks);
    assert!(parts.iter().all(|p| p.get("thought") != Some(&json!(true))));
    let sig = parts.iter().find(|p| p.get("text") == Some(&json!("ok"))).unwrap()["thoughtSignature"].as_str().unwrap();
    assert_eq!(decode_thinking(sig, &target), Some(json!({"type": "redacted_thinking", "data": "opaque_data"})));

    let req = json!({
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {}}, "thoughtSignature": sig}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "r"}}}]}
        ],
        "generationConfig": {"thinkingConfig": {"thinkingBudget": -1}}
    });
    let (msg, _) = genai_client::request(&req, "lead", &target, None).unwrap();
    assert_eq!(msg["max_tokens"], 4096);
    assert_eq!(msg["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
    assert_eq!(msg["messages"][1]["content"][0], json!({"type": "redacted_thinking", "data": "opaque_data"}));

    // Facts with max_output_tokens = 2048 and thinkingBudget = -1 -> budget 1024.
    let facts = Facts {
        reasoning: Reasoning::Always,
        reasoning_default_on: None,
        effort_levels: vec![],
        max_output_tokens: 2048,
        context_window: 128000,
        sampling: true,
        vision: true,
        structured_output: StructuredOutput::None,
        forced_tool_choice: true,
        verified_on: None,
        source: None,
    };
    let req_small = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {"thinkingConfig": {"thinkingBudget": -1}}
    });
    let (msg_small, _) = genai_client::request(&req_small, "lead", &target, Some(&facts)).unwrap();
    assert_eq!(msg_small["max_tokens"], 2048);
    assert_eq!(msg_small["thinking"], json!({"type": "enabled", "budget_tokens": 1024}));

    // Oversized redacted_thinking exceeding MARK_MAX produces no thoughtSignature.
    let mut enc2 = Encoder::new().with_target(target);
    let huge = "x".repeat(MARK_MAX);
    let sse2 = messages_sse(&[
        msg_start(),
        ("content_block_start", json!({"type": "content_block_start", "index": 0, "content_block": {"type": "redacted_thinking", "data": huge}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
        ("content_block_start", json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}})),
        ("content_block_delta", json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "ok"}})),
        ("content_block_stop", json!({"type": "content_block_stop", "index": 1})),
        ("message_delta", json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}})),
        ("message_stop", json!({"type": "message_stop"})),
    ]);
    let mut chunks2 = enc2.push(&sse2);
    chunks2.extend(enc2.finish());
    let parts2 = all_parts(&chunks2);
    assert!(parts2.iter().all(|p| p.get("thoughtSignature").is_none()));
}

#[test]
fn thinking_level_maps_budgets_effort_and_drops_sampling() {
    use zygo_config::Effort;
    let target = Target { provider: PROVIDER.into(), upstream_model: UPSTREAM_MODEL.into() };
    let facts_with_effort = Facts {
        reasoning: Reasoning::Switchable,
        reasoning_default_on: Some(true),
        effort_levels: vec![Effort::Low, Effort::Medium, Effort::High],
        max_output_tokens: 32_000,
        context_window: 128_000,
        sampling: true,
        vision: true,
        structured_output: StructuredOutput::None,
        forced_tool_choice: true,
        verified_on: None,
        source: None,
    };

    for (level, want_budget, want_effort) in [("LOW", 2048, "low"), ("medium", 8192, "medium"), ("HIGH", 16384, "high")] {
        let req = json!({
            "contents": [{"role": "user", "parts": [{"text": "go"}]}],
            "generationConfig": {
                "temperature": 0.4,
                "topP": 0.9,
                "thinkingConfig": {"includeThoughts": true, "thinkingLevel": level}
            }
        });
        let (msg, adj) = genai_client::request(&req, "lead", &target, Some(&facts_with_effort)).unwrap();
        assert_eq!(msg["thinking"], json!({"type": "enabled", "budget_tokens": want_budget}), "{level}");
        assert_eq!(msg["output_config"]["effort"], json!(want_effort), "{level}");
        assert!(msg.get("temperature").is_none(), "{level}: temperature should be dropped");
        assert!(msg.get("top_p").is_none(), "{level}: top_p should be dropped");
        assert!(adj.iter().any(|a| a.0 == "temperature_dropped_thinking"), "{adj:?}");
        assert!(adj.iter().any(|a| a.0 == "top_p_dropped_thinking"), "{adj:?}");
    }

    // Clamping when maxOutputTokens is smaller than mapped budget.
    let req_clamped = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {
            "maxOutputTokens": 4000,
            "thinkingConfig": {"thinkingLevel": "HIGH"}
        }
    });
    let (msg_clamped, adj_clamped) = genai_client::request(&req_clamped, "lead", &target, Some(&facts_with_effort)).unwrap();
    assert_eq!(msg_clamped["thinking"], json!({"type": "enabled", "budget_tokens": 3999}));
    assert!(adj_clamped.iter().any(|a| a.0 == "thinking_budget_clamped:16384>3999"), "{adj_clamped:?}");

    // Nearest effort level clamp when facts only supports Low and High.
    let facts_no_med = Facts { effort_levels: vec![Effort::Low, Effort::High], ..facts_with_effort.clone() };
    let req_med = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {"thinkingConfig": {"thinkingLevel": "MEDIUM"}}
    });
    let (msg_med, _) = genai_client::request(&req_med, "lead", &target, Some(&facts_no_med)).unwrap();
    assert_eq!(msg_med["output_config"]["effort"], json!("low"));

    // Empty effort_levels -> no output_config emitted.
    let facts_no_effort = Facts { effort_levels: vec![], ..facts_with_effort.clone() };
    let (msg_no_eff, _) = genai_client::request(&req_med, "lead", &target, Some(&facts_no_effort)).unwrap();
    assert!(msg_no_eff.get("output_config").is_none());
    assert_eq!(msg_no_eff["thinking"], json!({"type": "enabled", "budget_tokens": 8192}));

    // thinkingLevel: "NONE" -> thinking off, sampling preserved.
    let req_none = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {
            "temperature": 0.3,
            "topP": 0.8,
            "thinkingConfig": {"thinkingLevel": "NONE"}
        }
    });
    let (msg_none, _) = genai_client::request(&req_none, "lead", &target, Some(&facts_with_effort)).unwrap();
    assert!(msg_none.get("thinking").is_none());
    assert!(msg_none.get("output_config").is_none());
    assert_eq!(msg_none["temperature"], json!(0.3));
    assert_eq!(msg_none["top_p"], json!(0.8));

    // reasoning = None drops thinkingLevel and preserves sampling.
    let facts_none = Facts { reasoning: Reasoning::None, effort_levels: vec![], ..facts_with_effort.clone() };
    let req_high_sampling = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {
            "temperature": 0.5,
            "thinkingConfig": {"thinkingLevel": "HIGH"}
        }
    });
    let (msg_rn, adj_rn) = genai_client::request(&req_high_sampling, "lead", &target, Some(&facts_none)).unwrap();
    assert!(msg_rn.get("thinking").is_none());
    assert_eq!(msg_rn["temperature"], json!(0.5));
    assert!(adj_rn.iter().any(|a| a.0 == "thinking_dropped"), "{adj_rn:?}");

    // Missing thinking block on last model tool turn still disables thinking with thinkingLevel: "HIGH".
    let req_missing = json!({
        "contents": [
            {"role": "user", "parts": [{"text": "go"}]},
            {"role": "model", "parts": [{"functionCall": {"name": "read_file", "args": {}}}]},
            {"role": "user", "parts": [{"functionResponse": {"name": "read_file", "response": {"output": "r"}}}]}
        ],
        "generationConfig": {"thinkingConfig": {"thinkingLevel": "HIGH"}}
    });
    let (msg_missing, adj_missing) = genai_client::request(&req_missing, "lead", &target, Some(&facts_with_effort)).unwrap();
    assert!(msg_missing.get("thinking").is_none());
    assert!(msg_missing.get("output_config").is_none());
    assert!(adj_missing.iter().any(|a| a.0 == "thinking_off_missing_block"), "{adj_missing:?}");

    // thinkingBudget enabled also drops temperature and top_p.
    let req_budget_sampling = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {
            "temperature": 0.2,
            "topP": 0.7,
            "thinkingConfig": {"thinkingBudget": 2048}
        }
    });
    let (msg_bs, _) = genai_client::request(&req_budget_sampling, "lead", &target, Some(&facts_with_effort)).unwrap();
    assert_eq!(msg_bs["thinking"], json!({"type": "enabled", "budget_tokens": 2048}));
    assert!(msg_bs.get("temperature").is_none());
    assert!(msg_bs.get("top_p").is_none());

    // Invalid / non-string thinkingLevel -> 400 error.
    for bad_level in [json!("EXTREME"), json!(42), json!(true)] {
        let req_bad = json!({
            "contents": [{"role": "user", "parts": [{"text": "go"}]}],
            "generationConfig": {"thinkingConfig": {"thinkingLevel": bad_level}}
        });
        assert!(genai_client::request(&req_bad, "lead", &target, Some(&facts_with_effort)).is_err(), "{bad_level}");
    }
}

#[test]
fn thinking_level_reaches_responses_upstream_as_reasoning_effort() {
    let extra = r#"
[[model]]
id = "effort-model"
[model.facts]
reasoning = "switchable"
reasoning_default_on = true
effort_levels = ["low", "medium", "high"]
max_output_tokens = 32000
context_window = 128000
sampling = true
vision = true
structured_output = "none"
forced_tool_choice = true
[[model.route]]
provider = "p-rs"
upstream_model = "up-effort"

[role.effort-test]
model = "effort-model"
description = "model with effort levels"
"#;
    let h = Harness::start(Dialect::Openai, agent_agy(), extra);
    let sse = messages_sse(&[
        ("response.created", json!({"type": "response.created", "response": {"id": "resp_1", "model": "up-effort"}})),
        (
            "response.output_item.added",
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        ),
        (
            "response.content_part.added",
            json!({"type": "response.content_part.added", "output_index": 0, "content_index": 0, "part": {"type": "output_text", "text": ""}}),
        ),
        ("response.output_text.delta", json!({"type": "response.output_text.delta", "output_index": 0, "content_index": 0, "delta": "ok"})),
        ("response.output_text.done", json!({"type": "response.output_text.done", "output_index": 0, "content_index": 0, "text": "ok"})),
        (
            "response.output_item.done",
            json!({"type": "response.output_item.done", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}}),
        ),
        (
            "response.completed",
            json!({"type": "response.completed", "response": {"id": "resp_1", "model": "up-effort", "status": "completed", "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}}}),
        ),
    ]);
    h.reply_with(200, "text/event-stream", sse);
    let body = json!({
        "contents": [{"role": "user", "parts": [{"text": "go"}]}],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingLevel": "HIGH"}}
    });
    let (status, _, _) = h.post("genai/v1beta/models/effort-test:streamGenerateContent?alt=sse", &body);
    assert_eq!(status, StatusCode::OK);
    let sent = &h.upstream_bodies()[0];
    assert_eq!(sent["reasoning"]["effort"], json!("high"), "upstream body: {sent}");
}
