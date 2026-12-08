//! The kind seam at stage 5 (auth providers design A§6 first item, A§5.1 row `api-key`): stage 5 gets the credential
//! and the headers of a candidate from its kind. Unit tests of `kind::of`, then the request path through
//! `ProviderStage` with the mock upstream of the Responses harness on 127.0.0.1.

#[path = "support/responses.rs"]
mod support;

use std::collections::HashMap;

use http::HeaderMap;
use serde_json::{json, Value};
use support::{Harness, MODEL};
use zygo_config::keys::Secret;
use zygo_config::{Dialect, KeyRef, Provider, ProviderKind as Kind};
use zygo_core::ids::ulid;
use zygo_core::Agent;
use zygo_proxy::kind::{self, Credential, Missing, RequestCtx};
use zygo_proxy::provider::KeyResolver;

const M: &str = "anthropic/v1/messages";

struct TestKeys(HashMap<String, Secret>);

impl KeyResolver for TestKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        match r {
            KeyRef::Keychain(n) => self.0.get(n).cloned(),
            KeyRef::Env(_) => None,
        }
    }
}

fn agent() -> Agent {
    "claude-code".parse::<Agent>().unwrap()
}

/// A key value built at run time (no credential-shaped literal).
fn key_value() -> String {
    format!("test-key-seam-{}", ulid())
}

/// The store holds `keychain:k-set` only.
fn keys(v: &str) -> TestKeys {
    TestKeys([("k-set".to_string(), Secret::new(v))].into_iter().collect())
}

fn provider(kind: Kind, key: Option<&str>) -> Provider {
    Provider {
        name: "p".into(),
        kind,
        base_url: "https://upstream.invalid".into(),
        dialects: vec![Dialect::Anthropic],
        key: key.map(|n| KeyRef::Keychain(n.into())),
        ..Default::default()
    }
}

fn credential(p: &Provider, k: &TestKeys) -> Result<Credential, Missing> {
    let headers = HeaderMap::new();
    kind::of(p.kind).credential(p, &RequestCtx { keys: k, agent: agent(), headers: &headers })
}

fn msg() -> Value {
    json!({"model": MODEL, "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]})
}

fn msg_for(model: &str) -> Value {
    json!({"model": model, "max_tokens": 64, "messages": [{"role": "user", "content": "hi"}]})
}

fn error_type(b: &[u8]) -> String {
    let v: Value = serde_json::from_slice(b).unwrap();
    v["error"]["type"].as_str().unwrap_or_default().to_string()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

const OK: &[u8] = br#"{"id":"msg_up","type":"message","role":"assistant","model":"up-rs","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":1}}"#;

/// Providers on the mock: `local` with no key, `gone` with a key the store lacks, `gone2` likewise, `sub` of the
/// `claude` kind. Model `m-mix` routes to `gone` then `local`; `m-gone` to `gone` and `gone2`; `m-kinds` to `gone` and
/// `sub`. `MODEL` also routes to `local`, `gone` and `sub` (pins).
const EXTRA: &str = "[[model.route]]\nprovider = \"local\"\nupstream_model = \"up-local\"\n\
[[model.route]]\nprovider = \"gone\"\nupstream_model = \"up-gone\"\n\
[[model.route]]\nprovider = \"sub\"\nupstream_model = \"up-sub\"\n\
[[model]]\nid = \"m-mix\"\n\
[[model.route]]\nprovider = \"gone\"\nupstream_model = \"up-mix-gone\"\n\
[[model.route]]\nprovider = \"local\"\nupstream_model = \"up-mix-local\"\n\
[[model]]\nid = \"m-gone\"\n\
[[model.route]]\nprovider = \"gone\"\nupstream_model = \"up-g1\"\n\
[[model.route]]\nprovider = \"gone2\"\nupstream_model = \"up-g2\"\n\
[[model]]\nid = \"m-kinds\"\n\
[[model.route]]\nprovider = \"gone\"\nupstream_model = \"up-k1\"\n\
[[model.route]]\nprovider = \"sub\"\nupstream_model = \"up-k2\"\n\
[provider.local]\nkind = \"api-key\"\nbase_url = \"{UPSTREAM}\"\ndialects = [\"anthropic\"]\n\
[provider.gone]\nkind = \"api-key\"\nbase_url = \"{UPSTREAM}\"\ndialects = [\"anthropic\"]\nkey = \"keychain:k-gone\"\n\
[provider.gone2]\nkind = \"api-key\"\nbase_url = \"{UPSTREAM}\"\ndialects = [\"anthropic\"]\nkey = \"keychain:k-gone2\"\n\
[provider.sub]\nkind = \"claude\"\n";

fn harness() -> Harness {
    Harness::start(Dialect::Anthropic, agent(), EXTRA)
}

/// A§5.1 row `api-key`: `x-api-key` for `anthropic`, `authorization: Bearer` for `openai` and `openai-chat`; each
/// value is marked sensitive.
#[test]
fn api_key_headers_by_dialect() {
    let k = key_value();
    let c = Credential::new(Secret::new(k.clone()));
    let a = kind::of(Kind::ApiKey).headers(&c, Dialect::Anthropic);
    assert_eq!(a.len(), 1);
    assert_eq!(a["x-api-key"].to_str().unwrap(), k);
    assert!(a["x-api-key"].is_sensitive());
    for d in [Dialect::Openai, Dialect::OpenaiChat] {
        let h = kind::of(Kind::ApiKey).headers(&c, d);
        assert_eq!(h.len(), 1, "{d:?}");
        assert_eq!(h["authorization"].to_str().unwrap(), format!("Bearer {k}"), "{d:?}");
        assert!(h["authorization"].is_sensitive(), "{d:?}");
    }
}

/// The key resolves from the provider's `key` reference into the credential.
#[test]
fn api_key_credential_holds_the_resolved_key() {
    let k = key_value();
    let c = credential(&provider(Kind::ApiKey, Some("k-set")), &keys(&k)).unwrap();
    assert_eq!(c.secret().map(Secret::expose), Some(k.as_str()));
}

/// A provider with no `key` sends no credential: an empty credential and no header, for each dialect.
#[test]
fn provider_without_key_sends_no_credential() {
    let c = credential(&provider(Kind::ApiKey, None), &keys(&key_value())).unwrap();
    assert!(c.secret().is_none());
    for d in [Dialect::Anthropic, Dialect::Openai, Dialect::OpenaiChat] {
        assert!(kind::of(Kind::ApiKey).headers(&c, d).is_empty(), "{d:?}");
    }
}

/// The request path: a pinned provider with no `key` gets the request with no `x-api-key` and no `authorization`.
#[test]
fn provider_without_key_sends_no_credential_upstream() {
    let h = harness();
    h.reply_with(200, "application/json", OK.to_vec());
    let (s, _, b) = h.post(M, &msg_for(&format!("{MODEL}@local")));
    assert_eq!(s.as_u16(), 200, "{}", String::from_utf8_lossy(&b));
    let sent = h.upstream_headers();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].get("x-api-key").is_none() && sent[0].get("authorization").is_none(), "{:?}", sent[0].keys().collect::<Vec<_>>());
}

/// A key that does not resolve is `Missing::NoKey`.
#[test]
fn unresolved_key_is_missing() {
    let r = credential(&provider(Kind::ApiKey, Some("k-gone")), &keys(&key_value()));
    assert_eq!(r.err(), Some(Missing::NoKey));
}

/// The request path: a candidate whose key does not resolve drops and the next one serves; when each candidate
/// dropped for that reason the reply is 503 `zygo_provider_key_missing`; an unpinned `claude` candidate with no login
/// does not count (PX-1), so `m-kinds` (`gone`, then `sub`) is `zygo_provider_key_missing` too.
#[test]
fn unresolved_key_drops_candidate() {
    let h = harness();
    h.reply_with(200, "application/json", OK.to_vec());
    let (s, _, b) = h.post(M, &msg_for("m-mix"));
    assert_eq!(s.as_u16(), 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(h.upstream_bodies().iter().map(|v| v["model"].as_str().unwrap().to_string()).collect::<Vec<_>>(), ["up-mix-local"]);

    for model in ["m-gone".to_string(), format!("{MODEL}@gone")] {
        let (s, _, b) = h.post(M, &msg_for(&model));
        assert_eq!((s.as_u16(), error_type(&b)), (503, "zygo_provider_key_missing".to_string()), "{model}");
    }
    let (s, _, b) = h.post(M, &msg_for("m-kinds"));
    assert_eq!((s.as_u16(), error_type(&b)), (503, "zygo_provider_key_missing".to_string()));
    assert_eq!(h.upstream_bodies().len(), 1, "no dropped candidate reaches the upstream");
}

/// A kind with no credential for the request (`claude` with no login) drops its candidate: no credential, for a reason
/// other than a key. A pin to `claude` then gives `zygo_claude_no_login` (AP-7). The `codex` kind reads a login file;
/// its tests (`codex_kind`) give it a temporary account directory.
#[test]
fn kind_without_impl_drops_candidate() {
    for k in [Kind::Claude] {
        let r = credential(&provider(k, None), &keys(&key_value()));
        assert_eq!(r.err(), Some(Missing::NoLogin), "{k}");
        assert!(!kind::usable(&provider(k, None), &keys(&key_value()), agent(), false), "{k}");
    }
    let h = harness();
    h.reply_with(200, "application/json", OK.to_vec());
    let (s, _, b) = h.post(M, &msg_for(&format!("{MODEL}@sub")));
    assert_eq!((s.as_u16(), error_type(&b)), (401, "zygo_claude_no_login".to_string()));
    assert!(h.upstream_bodies().is_empty());
}

/// `usable`: the stage 5 check without a request.
#[test]
fn usable_is_the_stage_5_check() {
    let k = keys(&key_value());
    assert!(kind::usable(&provider(Kind::ApiKey, Some("k-set")), &k, agent(), false));
    assert!(kind::usable(&provider(Kind::ApiKey, None), &k, agent(), false));
    assert!(!kind::usable(&provider(Kind::ApiKey, Some("k-gone")), &k, agent(), false));
    let off = Provider { enabled: false, ..provider(Kind::ApiKey, Some("k-set")) };
    assert!(!kind::usable(&off, &k, agent(), false));
    let clear = Provider { base_url: "http://upstream.invalid".into(), ..provider(Kind::ApiKey, Some("k-set")) };
    assert!(!kind::usable(&clear, &k, agent(), false));
}

/// The credential never prints its secret.
#[test]
fn credential_debug_hides_the_secret() {
    let k = key_value();
    let c = Credential::new(Secret::new(k.clone()));
    let shown = format!("{c:?} {c:#?} {:?}", Credential::none());
    assert!(!shown.contains(&k), "{shown}");
}

/// The response scrub (K§6.4.4) receives the key of the kind's credential: the upstream got the key in
/// `x-api-key`; its echo of the key in a reply body and in a reply header never reaches the client.
#[test]
fn scrub_receives_the_credential_key() {
    let h = harness();
    let k = h.provider_key().to_string();
    let up =
        serde_json::to_vec(&json!({"type":"error","error":{"type":"authentication_error","message":format!("invalid x-api-key: {k}")}})).unwrap();
    h.reply_with(401, &format!("application/json\r\nx-echo-key: {k}"), up);
    let (s, hd, b) = h.post(M, &msg());
    assert_eq!(s.as_u16(), 401);
    assert_eq!(h.upstream_headers()[0]["x-api-key"].to_str().unwrap(), k);
    assert!(!contains(&b, k.as_bytes()), "{}", String::from_utf8_lossy(&b));
    assert!(contains(&b, b"[REDACTED]"));
    assert!(hd.get("x-echo-key").is_none());
    let adj = hd.get("x-zygo-adjustments").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
    assert!(adj.split(',').any(|a| a == "key_header_dropped"), "{adj}");
}
