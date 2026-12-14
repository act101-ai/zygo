//! RS-3: `POST /openai/v1/responses` (K§6.4.1-6.4.4, K§6.7, K§11 items 12, 14, 20): identity and the OpenAI error
//! shape, the field lists at the route, the request side toward Anthropic and chat upstreams, upstream errors before
//! the first byte, redaction and the usage row. Mock upstream on 127.0.0.1; no agent binary, no network.

#[path = "support/responses.rs"]
mod support;

use std::collections::BTreeSet;

use serde_json::{json, Value};
use support::{codex_request, Harness, MAX_OUTPUT, MODEL, PROVIDER, UPSTREAM_MODEL};
use zygo_config::Dialect::{Anthropic as A, OpenaiChat as C};
use zygo_core::Agent;
use zygo_proxy::translate::responses_client::{IGNORED, NO_STATE, REFUSED};

const R: &str = "openai/v1/responses";
const FIXTURES: [&str; 4] = ["first-turn", "after-function-call-output", "after-custom-tool-call-output", "turn-with-reasoning"];

fn start(d: zygo_config::Dialect) -> Harness {
    Harness::start(d, "claude-code".parse::<Agent>().unwrap(), "")
}

/// An OpenAI error body: an object with `error` and no top-level `type`; returns `error`.
fn oai_err(b: &[u8]) -> Value {
    let v: Value = serde_json::from_slice(b).unwrap_or_else(|_| panic!("not JSON: {}", String::from_utf8_lossy(b)));
    let o = v.as_object().expect("an object");
    assert!(o.contains_key("error"), "{v}");
    assert!(!o.contains_key("type"), "{v}");
    v["error"].clone()
}

fn hv(h: &http::HeaderMap, n: &str) -> String {
    h.get(n).map(|v| v.to_str().unwrap().to_string()).unwrap_or_default()
}

fn no_sse(b: &[u8]) {
    let has = |n: &[u8]| b.windows(n.len()).any(|w| w == n);
    assert!(!has(b"event:") && !has(b"data:"), "{}", String::from_utf8_lossy(b));
}

/// No `facts_missing` and no `blocks_dropped:*` in `x-zygo-adjustments`.
fn clean_adjustments(h: &http::HeaderMap) {
    let a = hv(h, "x-zygo-adjustments");
    for item in a.split(',').filter(|s| !s.is_empty()) {
        assert!(item != "facts_missing" && !item.starts_with("blocks_dropped:"), "{a}");
    }
}

#[test]
fn identity_missing_session_header_openai_shape() {
    let h = start(A);
    let bearer = format!("Bearer {}", h.token());
    let (s, _, b) = h.post_as(R, &[("authorization", &bearer)], &codex_request("first-turn"));
    assert_eq!(s, 401);
    assert_eq!(oai_err(&b)["type"], "zygo_token_invalid");
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn identity_wrong_bearer_or_session_openai_shape() {
    let h = start(A);
    let body = codex_request("first-turn");
    let (s, _, b) = h.post_as(R, &[("authorization", "Bearer wrong-token"), ("x-zygo-session", h.session_id())], &body);
    assert_eq!((s.as_u16(), oai_err(&b)["type"].clone()), (401, json!("zygo_token_invalid")));
    let bearer = format!("Bearer {}", h.token());
    let (s, _, b) = h.post_as(R, &[("authorization", &bearer), ("x-zygo-session", "no-such-session")], &body);
    assert_eq!((s.as_u16(), oai_err(&b)["type"].clone()), (401, json!("zygo_session_unknown")));
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn unknown_field_400_before_upstream() {
    let h = start(A);
    let mut body = codex_request("first-turn");
    body["rs3_field"] = json!(1);
    let (s, _, b) = h.post(R, &body);
    assert_eq!(s, 400);
    let e = oai_err(&b);
    assert_eq!((e["type"].clone(), e["message"].clone()), (json!("zygo_bad_request"), json!("unknown field: rs3_field")));
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn refused_fields_400_before_upstream() {
    let h = start(A);
    for f in REFUSED {
        let mut body = codex_request("first-turn");
        body[f] = json!("x");
        let (s, _, b) = h.post(R, &body);
        assert_eq!(s, 400, "{f}");
        let e = oai_err(&b);
        assert_eq!((e["type"].clone(), e["message"].clone()), (json!("zygo_bad_request"), json!(format!("{f}: {NO_STATE}"))));
    }
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn proxy_error_after_identity_openai_shape() {
    let h = start(A);
    let mut body = codex_request("first-turn");
    body["model"] = json!("@no-such-model");
    let (s, _, b) = h.post(R, &body);
    assert_eq!((s.as_u16(), oai_err(&b)["type"].clone()), (400, json!("zygo_unknown_model")));
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn captured_requests_reach_anthropic_as_messages() {
    let h = start(A);
    for f in FIXTURES {
        let (s, rh, _) = h.post(R, &codex_request(f));
        assert_eq!(s, 400, "{f}: the mock's status");
        assert_eq!(h.upstream_paths().last().map(String::as_str), Some("/v1/messages"), "{f}");
        let v = h.upstream_bodies().pop().unwrap();
        assert_eq!(v["model"], UPSTREAM_MODEL, "{f}");
        assert_eq!(v["max_tokens"], MAX_OUTPUT, "{f}");
        let m = v["messages"].as_array().unwrap_or_else(|| panic!("{f}: messages {v}"));
        assert!(!m.is_empty() && m[0]["role"] == "user", "{f}: {v}");
        assert!(v.get("input").is_none(), "{f}");
        for k in IGNORED {
            assert!(v.get(k).is_none(), "{f}: {k}");
        }
        let uh = h.upstream_headers().pop().unwrap();
        assert_eq!(hv(&uh, "anthropic-version"), "2023-06-01", "{f}");
        assert_eq!(hv(&uh, "x-api-key"), h.provider_key(), "{f}");
        assert!(uh.get("authorization").is_none(), "{f}");
        assert!(!uh.keys().any(|k| k.as_str().starts_with("x-zygo-")), "{f}");
        clean_adjustments(&rh);
    }
}

#[test]
fn captured_requests_reach_chat_as_chat() {
    let h = start(C);
    for f in FIXTURES {
        let (_, rh, _) = h.post(R, &codex_request(f));
        assert_eq!(h.upstream_paths().last().map(String::as_str), Some("/v1/chat/completions"), "{f}");
        let v = h.upstream_bodies().pop().unwrap();
        assert_eq!(v["model"], UPSTREAM_MODEL, "{f}");
        assert!(v["messages"].as_array().is_some_and(|m| !m.is_empty()), "{f}: {v}");
        assert_eq!(v["stream"], true, "{f}");
        assert!(v.get("input").is_none() && v.get("system").is_none(), "{f}");
        // The chat translator's own `stream_options` on a streaming request (`translate/chat.rs`); no fixture sends one.
        assert_eq!(v["stream_options"], json!({"include_usage": true}), "{f}");
        for k in IGNORED.into_iter().filter(|k| *k != "stream_options") {
            assert!(v.get(k).is_none(), "{f}: {k}");
        }
        let uh = h.upstream_headers().pop().unwrap();
        assert_eq!(hv(&uh, "authorization"), format!("Bearer {}", h.provider_key()), "{f}");
        assert!(uh.get("x-api-key").is_none() && uh.get("anthropic-version").is_none(), "{f}");
        clean_adjustments(&rh);
    }
}

#[test]
fn upstream_529_before_first_byte_streaming() {
    let h = start(A);
    h.reply_with(529, "application/json", br#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#.to_vec());
    let body = codex_request("first-turn");
    assert_eq!(body["stream"], true);
    let (s, rh, b) = h.post(R, &body);
    assert_eq!(s.as_u16(), 529);
    assert!(hv(&rh, "content-type").starts_with("application/json"), "{rh:?}");
    assert_eq!(oai_err(&b), json!({"type":"overloaded_error","message":"Overloaded"}));
    no_sse(&b);
}

/// The PC14 shape: the keys, type, param and code of `context-400.json`'s error, and `message`.
fn pc14(b: &[u8], message: &str) {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex/errors/context-400.json");
    let want: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
    let want = &want["error"];
    let e = oai_err(b);
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(keys(&e), keys(want), "{e}");
    for k in ["type", "param", "code"] {
        assert_eq!(e[k], want[k], "{k}");
    }
    assert_eq!(e["message"], message);
    no_sse(b);
}

#[test]
fn over_long_prompt_anthropic_pc14() {
    let h = start(A);
    h.reply_with(
        400,
        "application/json",
        br#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 250001 tokens > 200000 maximum"}}"#.to_vec(),
    );
    let (s, _, b) = h.post(R, &codex_request("first-turn"));
    assert_eq!(s, 400);
    pc14(&b, "prompt is too long: 250001 tokens > 200000 maximum");
}

#[test]
fn over_long_prompt_chat_pc14() {
    let h = start(C);
    h.reply_with(
        400,
        "application/json",
        json!({"error":{"message":"This model's maximum context length is 128000 tokens. However, your messages resulted in 130000 tokens.",
            "type":"invalid_request_error","param":"messages","code":"context_length_exceeded"}})
        .to_string()
        .into_bytes(),
    );
    let (s, _, b) = h.post(R, &codex_request("first-turn"));
    assert_eq!(s, 400);
    pc14(&b, "prompt is too long: 130000 tokens > 128000 maximum");
}

#[test]
fn redaction_acts_on_input() {
    let h = Harness::start(A, "claude-code".parse::<Agent>().unwrap(), "[redaction.content]\ndeny = [\"plimsoq\"]\n");
    // Built at run time (no credential-shaped literal).
    let k = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
    let mut body = codex_request("first-turn");
    body["input"].as_array_mut().unwrap().push(json!({"type":"message","role":"user",
        "content":[{"type":"input_text","text": format!("key {k} and plimsoq")}]}));
    let (_, rh, _) = h.post(R, &body);
    let sent = h.upstream_bodies().pop().expect("one upstream request").to_string();
    assert!(!sent.contains(&k), "the secret reached the upstream");
    assert!(!sent.contains("plimsoq"), "the denied word reached the upstream");
    assert_eq!(hv(&rh, "x-zygo-redacted"), "1");
}

#[test]
fn attribution_row_for_responses_route() {
    let h = start(A);
    let mut body = codex_request("first-turn");
    body["model"] = json!("code");
    let (s, rh, _) = h.post(R, &body);
    assert_eq!(s, 400);
    assert_eq!(h.upstream_bodies().pop().unwrap()["model"], UPSTREAM_MODEL);
    assert_eq!((hv(&rh, "x-zygo-role"), hv(&rh, "x-zygo-model")), ("code".to_string(), MODEL.to_string()));
    let rows = h.usage_rows();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.route, "/openai/v1/responses");
    assert_eq!(r.agent, "claude-code");
    assert_eq!(r.role_served.as_deref(), Some("code"));
    assert_eq!((r.model.as_str(), r.provider.as_str(), r.status), (MODEL, PROVIDER, 400));
}

#[test]
fn over_long_prompt_anthropic_limit_text_pc14() {
    let h = start(A);
    h.reply_with(
        400,
        "application/json",
        br#"{"type":"error","error":{"type":"invalid_request_error","message":"input length and `max_tokens` exceed context limit: 180000 + 32000 > 200000, decrease input length or `max_tokens` and try again"}}"#.to_vec(),
    );
    let (s, _, b) = h.post(R, &codex_request("first-turn"));
    assert_eq!(s, 400);
    // The upstream text in full (K§6.4.4: replaced characters, 512 at most); no token count is made up.
    pc14(&b, "input length and `max_tokens` exceed context limit: 180000 + 32000 > 200000, decrease input length or `max_tokens` and try again");
}

/// Only the full Anthropic form is a context-limit refusal; the bare phrase is an ordinary upstream error.
#[test]
fn bare_limit_phrase_is_ordinary_error() {
    let h = start(A);
    h.reply_with(
        400,
        "application/json",
        br#"{"type":"error","error":{"type":"invalid_request_error","message":"the tool said: we exceed context limit sometimes"}}"#.to_vec(),
    );
    let (s, _, b) = h.post(R, &codex_request("first-turn"));
    assert_eq!(s, 400);
    assert_eq!(oai_err(&b), json!({"type":"invalid_request_error","message":"the tool said: we exceed context limit sometimes"}));
}

fn identity<'a>(h: &'a Harness, bearer: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![("authorization", bearer), ("x-zygo-session", h.session_id())]
}

#[test]
fn client_anthropic_version_kept() {
    let h = start(A);
    let bearer = format!("Bearer {}", h.token());
    let mut hd = identity(&h, &bearer);
    hd.push(("anthropic-version", "2023-01-01"));
    h.post_as(R, &hd, &codex_request("first-turn"));
    let uh = h.upstream_headers().pop().expect("one upstream request");
    let v: Vec<_> = uh.get_all("anthropic-version").iter().map(|v| v.to_str().unwrap().to_string()).collect();
    assert_eq!(v, ["2023-01-01"]);
}

#[test]
fn chat_candidate_gets_no_anthropic_version() {
    let h = start(C);
    let bearer = format!("Bearer {}", h.token());
    let mut hd = identity(&h, &bearer);
    hd.push(("anthropic-version", "2023-01-01"));
    for headers in [identity(&h, &bearer), hd] {
        h.post_as(R, &headers, &codex_request("first-turn"));
        let uh = h.upstream_headers().pop().expect("one upstream request");
        assert!(uh.get("anthropic-version").is_none(), "{uh:?}");
    }
}

#[test]
fn body_over_limit_openai_shape() {
    let h = start(A);
    let body = json!({"model": MODEL, "input": "x".repeat((32 << 20) + 1)});
    let (s, _, b) = h.post(R, &body);
    assert_eq!((s.as_u16(), oai_err(&b)["type"].clone()), (413, json!("zygo_body_too_large")));
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn non_object_body_openai_shape() {
    let h = start(A);
    let (s, _, b) = h.post(R, &json!([1, 2]));
    let e = oai_err(&b);
    assert_eq!((s.as_u16(), e["type"].clone()), (400, json!("zygo_bad_request")), "{e}");
    assert!(h.upstream_bodies().is_empty());
}

#[test]
fn anthropic_route_errors_keep_anthropic_shape() {
    let h = start(A);
    let (s, _, b) = h.post_as("anthropic/v1/messages", &[], &json!({"model": MODEL, "max_tokens": 8, "messages": []}));
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!((s.as_u16(), v["type"].clone(), v["error"]["type"].clone()), (401, json!("error"), json!("zygo_token_invalid")));
    let (s, _, b) = h.post("anthropic/v1/messages", &json!({"model": "@no-such-model", "max_tokens": 8, "messages": []}));
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!((s.as_u16(), v["type"].clone(), v["error"]["type"].clone()), (400, json!("error"), json!("zygo_unknown_model")));
}

/// RS-5 round 2 review G1, K§6.4.3: with no `openai` candidate, `include` is in the safe-to-ignore list; an `include`
/// of another JSON type does not refuse the request. Toward `anthropic` and toward `openai-chat`.
#[test]
fn include_not_array_ignored_without_openai_candidate() {
    let message = json!({"id":"msg_up","type":"message","role":"assistant","model":UPSTREAM_MODEL,"content":[{"type":"text","text":"hi"}],
        "stop_reason":"end_turn","stop_sequence":null,"usage":{"input_tokens":7,"output_tokens":3}});
    let chat = json!({"id":"chatcmpl-1","object":"chat.completion","model":UPSTREAM_MODEL,
        "choices":[{"index":0,"message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}});
    for (d, reply, path) in [(A, message, "/v1/messages"), (C, chat, "/v1/chat/completions")] {
        let h = start(d);
        h.reply_with(200, "application/json", serde_json::to_vec(&reply).unwrap());
        let mut body = codex_request("first-turn");
        body["include"] = json!("x");
        body["stream"] = json!(false);
        let (s, _, b) = h.post(R, &body);
        assert_eq!(s.as_u16(), 200, "{d:?}: {}", String::from_utf8_lossy(&b));
        assert_eq!(serde_json::from_slice::<Value>(&b).unwrap()["object"], "response", "{d:?}");
        assert_eq!(h.upstream_paths(), [path], "{d:?}");
        assert!(h.upstream_bodies()[0].get("include").is_none(), "{d:?}");
    }
}
