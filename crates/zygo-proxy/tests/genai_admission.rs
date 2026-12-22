//! N9: genai conversation admission check (AP§9.3, AP§10).
//! Mock upstream on 127.0.0.1; no agent binary, no Google login, no network.

#[path = "support/responses.rs"]
mod support;

use std::path::PathBuf;

use http::StatusCode;
use serde_json::{json, Value};
use support::{Harness, UPSTREAM_MODEL};
use zygo_config::Dialect;
use zygo_core::resume_transport::{Key, ResumeTransportStore};
use zygo_core::Agent;

const STREAM_PATH: &str = "genai/v1beta/models/code:streamGenerateContent?alt=sse";
const GENERATE_PATH: &str = "genai/v1beta/models/code:generateContent";
const NOT_ADMITTED_MSG: &str = "zygo: this conversation was made without a profile; start a new conversation";
const HISTORY_STORE: &str = "/home/test/.gemini/antigravity-cli";

fn agent_agy() -> Agent {
    "agy".parse::<Agent>().unwrap()
}

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(b)))
}

fn text_json(text: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": "msg_adm",
        "type": "message",
        "role": "assistant",
        "model": UPSTREAM_MODEL,
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 10, "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0, "output_tokens": 2}
    }))
    .unwrap()
}

fn text_sse(text: &str) -> Vec<u8> {
    let mut out = String::new();
    for (name, data) in [
        (
            "message_start",
            json!({"type":"message_start","message":{"id":"msg_adm","type":"message","role":"assistant","model":UPSTREAM_MODEL,"content":[],"usage":{"input_tokens":10,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"output_tokens":0}}}),
        ),
        ("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})),
        ("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}})),
        ("content_block_stop", json!({"type":"content_block_stop","index":0})),
        ("message_delta", json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":2}})),
        ("message_stop", json!({"type":"message_stop"})),
    ] {
        out.push_str(&format!("event: {name}\ndata: {data}\n\n"));
    }
    out.into_bytes()
}

fn assert_forbidden_403(status: StatusCode, body: &[u8]) {
    assert_eq!(status, StatusCode::FORBIDDEN, "body: {}", String::from_utf8_lossy(body));
    let v = json_of(body);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["error"], "{v}");
    assert_eq!(v["error"]["code"], 403, "{v}");
    assert_eq!(v["error"]["status"], "PERMISSION_DENIED", "{v}");
    assert_eq!(v["error"]["message"], NOT_ADMITTED_MSG, "{v}");
}

fn history_request(root_cascade_id: Option<&str>) -> Value {
    let mut req = json!({
        "contents": [
            {"role": "user", "parts": [{"text": "first"}]},
            {"role": "model", "parts": [{"text": "reply"}]},
            {"role": "user", "parts": [{"text": "second"}]}
        ]
    });
    if let Some(id) = root_cascade_id {
        req["labels"] = json!({"root_cascade_id": id});
    }
    req
}

#[test]
fn history_with_unadmitted_or_missing_id_returns_403_without_reaching_provider() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    let store_dir = tempfile::tempdir().unwrap();
    h.set_genai_admission(store_dir.path().to_path_buf(), HISTORY_STORE.into());

    // Stream route: history + unadmitted ID -> 403.
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("11111111-1111-4111-8111-111111111111")));
    assert_forbidden_403(s, &b);

    // Non-stream route: history + unadmitted ID -> 403.
    let (s, _, b) = h.post(GENERATE_PATH, &history_request(Some("11111111-1111-4111-8111-111111111111")));
    assert_forbidden_403(s, &b);

    // History + missing root_cascade_id -> 403.
    let (s, _, b) = h.post(STREAM_PATH, &history_request(None));
    assert_forbidden_403(s, &b);

    // History + empty root_cascade_id -> 403.
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("")));
    assert_forbidden_403(s, &b);

    // Retrying after a refusal is still 403 (never accidentally admitted).
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("11111111-1111-4111-8111-111111111111")));
    assert_forbidden_403(s, &b);

    assert!(h.upstream_paths().is_empty(), "provider must not be reached on 403");
}

#[test]
fn new_conversation_admits_id_and_title_without_label_passes() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    let store_dir = tempfile::tempdir().unwrap();
    h.set_genai_admission(store_dir.path().to_path_buf(), HISTORY_STORE.into());

    // Title request: no model turn, no label -> passes on :generateContent.
    h.reply_with(200, "application/json", text_json("Short Title"));
    let title = json!({
        "contents": [{"role": "user", "parts": [{"text": "title this"}]}]
    });
    let (s, _, b) = h.post(GENERATE_PATH, &title);
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));

    // New conversation turn 1: no model turn, carries root_cascade_id -> passes and admits ID.
    let conv_id = "22222222-2222-4222-8222-222222222222";
    h.reply_with(200, "text/event-stream", text_sse("hello"));
    let turn1 = json!({
        "contents": [{"role": "user", "parts": [{"text": "hello"}]}],
        "labels": {"root_cascade_id": conv_id}
    });
    let (s, _, b) = h.post(STREAM_PATH, &turn1);
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));

    // Turn 2 with model history and same ID -> admitted!
    h.reply_with(200, "text/event-stream", text_sse("world"));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some(conv_id)));
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));

    // Different unadmitted ID with history is still refused.
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("33333333-3333-4333-8333-333333333333")));
    assert_forbidden_403(s, &b);

    assert_eq!(h.upstream_paths().len(), 3);
}

#[test]
fn prerecorded_proxy_entry_admits_history_on_first_turn_and_ignores_style_only_entry() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    let store_dir = tempfile::tempdir().unwrap();
    let store = ResumeTransportStore::new(PathBuf::from(store_dir.path()));

    let proxy_id = "conv-0001";
    let proxy_key = Key::new("agy", HISTORY_STORE, proxy_id).unwrap();
    store.record_proxy_mode(&proxy_key, Some("work".into())).unwrap();

    let style_only_id = "44444444-4444-4444-8444-444444444444";
    let style_key = Key::new("agy", HISTORY_STORE, style_only_id).unwrap();
    let g = store.reserve_generation().unwrap();
    store.save_choices_preserving_transport(&style_key, Some("none".into()), Default::default(), None, g).unwrap();

    h.set_genai_admission(store_dir.path().to_path_buf(), HISTORY_STORE.into());

    // Pre-recorded proxy entry passes on turn 1 even with model history (e.g. resumed session).
    h.reply_with(200, "text/event-stream", text_sse("resumed"));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some(proxy_id)));
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));

    // Case-insensitive match works for uppercase UUIDs.
    let upper_proxy_id = "55555555-5555-4555-8555-5555555555AA";
    let upper_key = Key::new("agy", HISTORY_STORE, &upper_proxy_id.to_ascii_lowercase()).unwrap();
    store.record_proxy_mode(&upper_key, Some("work".into())).unwrap();
    h.reply_with(200, "text/event-stream", text_sse("resumed-upper"));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some(upper_proxy_id)));
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));

    // A style-only entry (transport: None) is NOT admitted.
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some(style_only_id)));
    assert_forbidden_403(s, &b);

    assert_eq!(h.upstream_paths().len(), 2);
}

#[test]
fn invalid_new_conversation_requests_do_not_admit_root_cascade_id() {
    let h = Harness::start(Dialect::Anthropic, agent_agy(), "");
    let store_dir = tempfile::tempdir().unwrap();
    h.set_genai_admission(store_dir.path().to_path_buf(), HISTORY_STORE.into());

    // Missing contents -> 400, and ID is NOT admitted.
    let missing_contents = json!({
        "labels": {"root_cascade_id": "native-bad"}
    });
    let (s, _, b) = h.post(STREAM_PATH, &missing_contents);
    assert_eq!(s, StatusCode::BAD_REQUEST, "body: {}", String::from_utf8_lossy(&b));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("native-bad")));
    assert_forbidden_403(s, &b);

    // Non-array contents -> 400, and ID is NOT admitted.
    let bad_contents = json!({
        "contents": "not-an-array",
        "labels": {"root_cascade_id": "native-bad-nonarray"}
    });
    let (s, _, b) = h.post(STREAM_PATH, &bad_contents);
    assert_eq!(s, StatusCode::BAD_REQUEST, "body: {}", String::from_utf8_lossy(&b));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("native-bad-nonarray")));
    assert_forbidden_403(s, &b);

    // Valid user-only contents + cachedContent -> 400, and ID is NOT admitted.
    let cached = json!({
        "cachedContent": "cachedContents/abc",
        "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
        "labels": {"root_cascade_id": "native-bad-2"}
    });
    let (s, _, b) = h.post(STREAM_PATH, &cached);
    assert_eq!(s, StatusCode::BAD_REQUEST, "body: {}", String::from_utf8_lossy(&b));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("native-bad-2")));
    assert_forbidden_403(s, &b);

    // Valid user-only contents + googleSearch -> 501, and ID is NOT admitted.
    let search = json!({
        "contents": [{"role": "user", "parts": [{"text": "search"}]}],
        "tools": [{"googleSearch": {}}],
        "labels": {"root_cascade_id": "native-bad-3"}
    });
    let (s, _, b) = h.post(STREAM_PATH, &search);
    assert_eq!(s, StatusCode::NOT_IMPLEMENTED, "body: {}", String::from_utf8_lossy(&b));
    let (s, _, b) = h.post(STREAM_PATH, &history_request(Some("native-bad-3")));
    assert_forbidden_403(s, &b);

    assert!(h.upstream_paths().is_empty(), "provider must not be reached on invalid or refused requests");
}
