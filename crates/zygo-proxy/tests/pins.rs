//! Pins in `resolve()` (auth providers design A§5.3, A-D22; A§9 item 2): a pinned role or request name has one
//! candidate, the pinned route; an unpinned one has the routes in config order with the runtime cache pin (§10.4) first.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::keys::Secret;
use zygo_config::profile::Profile;
use zygo_config::{load_with_builtin, CustomRole, Dialect, KeyRef, LoadContext, Merged, Provider};
use zygo_core::ids::ulid;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::resolve::{resolve, Resolved};
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, ManualClock, SessionGrant, SessionRequest, SessionState};
use zygo_proxy::{Proxy, ProxyHandle};

struct TestKeys(HashMap<String, Secret>);

impl KeyResolver for TestKeys {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        match r {
            KeyRef::Keychain(n) => self.0.get(n).cloned(),
            KeyRef::Env(_) => None,
        }
    }
}

/// An `anthropic` provider on a closed loopback port: no request in this file reaches it.
fn provider(name: &str) -> String {
    format!(
        "[provider.{name}]\nkind = \"api-key\"\nbase_url = \"http://127.0.0.1:9/{name}\"\ndialects = [\"anthropic\"]\nkey = \"keychain:k-{name}\"\n"
    )
}

fn model(id: &str, routes: &[&str]) -> String {
    let mut s = format!("[[model]]\nid = \"{id}\"\n");
    for p in routes {
        s += &format!("[[model.route]]\nprovider = \"{p}\"\nupstream_model = \"up-{id}-{p}\"\n");
    }
    s
}

/// Providers `a`, `b`, `c`, `d` (no route); model `m` routes to `a`, `b`, `c`; `solo` to `a` only. Role `lead` is
/// pinned to `b`, `code` and `read` are not.
fn text() -> String {
    let mut t = String::from("[role.lead]\nmodel = \"m@b\"\n[role.code]\nmodel = \"m\"\n[role.read]\nmodel = \"solo\"\n");
    for p in ["a", "b", "c", "d"] {
        t += &provider(p);
    }
    t + &model("m", &["a", "b", "c"]) + "[model.facts]\ncontext_window = 123456\n" + &model("solo", &["a"])
}

fn paths(d: &Path) -> Paths {
    Paths {
        config_file: d.join("config.toml"),
        cache_dir: d.join("cache"),
        data_dir: d.join("data"),
        sessions_dir: d.join("cache/sessions"),
        marketplaces_dir: d.join("cache/marketplaces"),
        plugin_store: d.join("data/plugins"),
        approvals_file: d.join("data/approvals.toml"),
        usage_db: d.join("data/usage.db"),
    }
}

fn cfg(d: &TempDir) -> Merged {
    std::fs::write(d.path().join("config.toml"), text()).unwrap();
    load_with_builtin(&LoadContext { paths: paths(d.path()), repo: None, team: None }, toml::Table::new()).unwrap()
}

struct T {
    _d: TempDir,
    h: ProxyHandle,
}

/// A proxy whose key store holds the keys of `keys` (provider names).
fn start(keys: &[&str]) -> T {
    let d = TempDir::new().unwrap();
    let k = keys.iter().map(|n| (format!("k-{n}"), Secret::new(format!("test-key-{n}-{}", ulid())))).collect();
    let o = StartOpts { clock: ManualClock::new(), keys: Arc::new(TestKeys(k)), ..Default::default() };
    let h = Proxy::start_local_with(Arc::new(cfg(&d)), o).unwrap();
    T { _d: d, h }
}

fn grant(h: &ProxyHandle, profile: Option<Profile>) -> SessionGrant {
    h.create_session(SessionRequest {
        agent: "claude-code".parse::<Agent>().unwrap(),
        agent_version: "2.1.328".into(),
        profile,
        mode: LaunchMode::Key,
        repo: None,
        work: None,
        pane_learn_capture: None,
        learn_capture: None,
        stored_values: Vec::new(),
        known_plugins: Default::default(),
        plugin_set: None,
    })
    .unwrap()
}

fn session(t: &T, profile: Option<Profile>) -> Arc<SessionState> {
    t.h.session(&grant(&t.h, profile).session).unwrap()
}

/// Profile `p`: `code` overridden to `m@c`; custom role `bench` on `m@b`.
fn profile() -> Profile {
    Profile {
        name: "p".into(),
        overrides: BTreeMap::from([("code".to_string(), "m@c".to_string())]),
        roles: BTreeMap::from([(
            "bench".to_string(),
            CustomRole { model: "m@b".into(), description: "Runs benchmarks.".into(), prompt: "You run benchmarks.".into(), writes: false },
        )]),
        ..Default::default()
    }
}

fn names(v: &[Provider]) -> Vec<&str> {
    v.iter().map(|p| p.name.as_str()).collect()
}

fn ok(name: &str, s: &SessionState) -> Resolved {
    resolve(name, Dialect::Anthropic, s, &s.cfg).unwrap_or_else(|e| panic!("{name}: {}", e.code))
}

fn code(name: &str, s: &SessionState) -> &'static str {
    resolve(name, Dialect::Anthropic, s, &s.cfg).map(|_| "ok").unwrap_or_else(|e| e.code)
}

/// (role, model, pin, candidate names, upstream models).
fn shape(r: &Resolved) -> (&str, &str, Option<&str>, Vec<&str>, Vec<&str>) {
    let ups = r.candidates.iter().map(|p| p.upstream_model.as_str()).collect();
    (r.role.as_str(), r.model.as_str(), r.pin.as_deref(), names(&r.candidates), ups)
}

#[test]
fn role_model_pin_gives_the_pinned_route_only() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    assert_eq!(shape(&ok("lead", &s)), ("lead", "m", Some("b"), vec!["b"], vec!["up-m-b"]));
}

#[test]
fn profile_override_pin_gives_the_pinned_route_only() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, Some(profile()));
    assert_eq!(shape(&ok("code", &s)), ("code", "m", Some("c"), vec!["c"], vec!["up-m-c"]));
    // The session config shows the override as written.
    let g = grant(&t.h, Some(profile()));
    assert_eq!(g.config.roles["code"].model, "m@c");
}

#[test]
fn profile_custom_role_pin_gives_the_pinned_route_only() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, Some(profile()));
    assert_eq!(shape(&ok("bench", &s)), ("bench", "m", Some("b"), vec!["b"], vec!["up-m-b"]));
}

#[test]
fn request_name_pin_gives_the_pinned_route_only() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    let r = ok("m@c", &s);
    assert_eq!(shape(&r), ("direct", "m", Some("c"), vec!["c"], vec!["up-m-c"]));
    assert_eq!((r.requested.as_str(), r.one_m), ("m", false));
    // A role with a pin in the request: the request's pin wins over the role's.
    assert_eq!(shape(&ok("lead@a", &s)), ("lead", "m", Some("a"), vec!["a"], vec!["up-m-a"]));
    assert_eq!(shape(&ok("code@b", &s)), ("code", "m", Some("b"), vec!["b"], vec!["up-m-b"]));
}

#[test]
fn no_pin_keeps_config_order_and_the_cache_pin() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    assert_eq!(shape(&ok("code", &s)), ("code", "m", None, vec!["a", "b", "c"], vec!["up-m-a", "up-m-b", "up-m-c"]));
    assert_eq!(shape(&ok("m", &s)).3, ["a", "b", "c"]);
    s.pins.lock().unwrap().insert("m".into(), "c".into());
    assert_eq!(shape(&ok("code", &s)).3, ["c", "a", "b"]);
    assert_eq!(shape(&ok("m", &s)).3, ["c", "a", "b"]);
    // The cache pin does not move a config pin.
    assert_eq!(shape(&ok("lead", &s)).3, ["b"]);
    assert_eq!(shape(&ok("m@a", &s)).3, ["a"]);
}

#[test]
fn pin_with_one_m() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    let r = ok("m@b[1m]", &s);
    assert_eq!(shape(&r), ("direct", "m", Some("b"), vec!["b"], vec!["up-m-b"]));
    assert_eq!((r.requested.as_str(), r.one_m), ("m", true));
    let r = ok("lead[1m]", &s);
    assert_eq!((shape(&r).3, r.one_m, r.requested.as_str()), (vec!["b"], true, "lead"));
}

#[test]
fn pin_to_a_provider_with_no_route_is_no_provider() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    for name in ["solo@b", "m@d", "m@nope", "m@", "solo@b[1m]"] {
        assert_eq!(code(name, &s), "zygo_no_provider", "{name}");
    }
    for name in ["@b", "@"] {
        assert_eq!(code(name, &s), "zygo_unknown_model", "{name}");
    }
}

#[test]
fn model_not_in_the_catalog_goes_to_its_provider_as_written() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    assert_eq!(shape(&ok("m@a@b", &s)), ("direct", "m@a", Some("b"), vec!["b"], vec!["m@a"]));
    assert_eq!(shape(&ok("nope@a", &s)), ("direct", "nope", Some("a"), vec!["a"], vec!["nope"]));
    assert_eq!(shape(&ok("nope", &s)), ("direct", "nope", None, vec!["a", "b", "c", "d"], vec!["nope"; 4]));
    assert_eq!(code("nope@zz", &s), "zygo_no_provider");
    let r = ok("nope[1m]", &s);
    assert_eq!((r.requested.as_str(), r.one_m, r.notional_prices.is_none()), ("nope", true, true));
}

fn post(h: &ProxyHandle, g: &SessionGrant, model: &str) -> (u16, String) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let body = json!({"model": model, "max_tokens": 16, "stream": true, "messages": [{"role": "user", "content": "hello"}]});
    rt.block_on(async {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(h.url().join("anthropic/v1/messages").unwrap())
            .header("x-api-key", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        let v: Value = serde_json::from_slice(&r.bytes().await.unwrap()).unwrap();
        (status, v["error"]["type"].as_str().unwrap_or_default().to_string())
    })
}

#[test]
fn pinned_candidate_without_key_is_not_replaced() {
    // `a` and `c` have keys; the pinned `b` has none.
    let t = start(&["a", "c"]);
    let g = grant(&t.h, None);
    for model in ["lead", "m@b", "m@b[1m]"] {
        assert_eq!(post(&t.h, &g, model), (503, "zygo_provider_key_missing".to_string()), "{model}");
    }
}

/// A local upstream that answers each of `n` requests with one whole Anthropic message (200).
fn upstream(n: usize) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let t = std::thread::spawn(move || {
        for _ in 0..n {
            let (mut c, _) = l.accept().unwrap();
            c.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 4096];
            let end = loop {
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i + 4;
                }
                let k = c.read(&mut b).unwrap();
                assert!(k > 0, "the request ended early");
                buf.extend_from_slice(&b[..k]);
            };
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).map_or(0, |v| v.trim().parse().unwrap());
            while buf.len() < end + len {
                let k = c.read(&mut b).unwrap();
                assert!(k > 0, "the body ended early");
                buf.extend_from_slice(&b[..k]);
            }
            let body = json!({"id": "msg_1", "type": "message", "role": "assistant", "model": "up-m-b", "content": [{"type": "text", "text": "hi"}],
                "stop_reason": "end_turn", "stop_sequence": null, "usage": {"input_tokens": 1, "output_tokens": 1}})
            .to_string();
            let _ =
                write!(c, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        }
    });
    (base, t)
}

/// A non-streamed request for `model`: the HTTP status.
fn post_whole(h: &ProxyHandle, g: &SessionGrant, model: &str) -> u16 {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let body = json!({"model": model, "max_tokens": 16, "messages": [{"role": "user", "content": "hello"}]});
    rt.block_on(async {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(h.url().join("anthropic/v1/messages").unwrap())
            .header("x-api-key", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        let _ = r.bytes().await.unwrap();
        status
    })
}

#[test] // A§5.3, §10.4: pinned traffic neither writes nor removes the cache pin of the unpinned list
fn a_pinned_request_leaves_the_cache_pin_alone() {
    let (base, up) = upstream(1);
    // `a` and `c` on a closed port; `b` on the local upstream.
    let text = text().replace("http://127.0.0.1:9/b", &format!("{base}/b"));
    let d = TempDir::new().unwrap();
    std::fs::write(d.path().join("config.toml"), text).unwrap();
    let cfg = load_with_builtin(&LoadContext { paths: paths(d.path()), repo: None, team: None }, toml::Table::new()).unwrap();
    let k = ["a", "b", "c"].iter().map(|n| (format!("k-{n}"), Secret::new(format!("test-key-{n}-{}", ulid())))).collect();
    let o = StartOpts { clock: ManualClock::new(), keys: Arc::new(TestKeys(k)), ..Default::default() };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    let g = grant(&h, None);
    let s = h.session(&g.session).unwrap();
    // A served pinned request: the unpinned list keeps its config order.
    assert_eq!(post_whole(&h, &g, "m@b"), 200);
    up.join().unwrap();
    assert_eq!(s.pins.lock().unwrap().get("m"), None, "a pinned request wrote the cache pin");
    assert_eq!(shape(&ok("m", &s)).3, ["a", "b", "c"]);
    // A failed pinned request: the cache pin stays.
    s.pins.lock().unwrap().insert("m".into(), "c".into());
    assert_eq!(post_whole(&h, &g, "m@a"), 503);
    assert_eq!(s.pins.lock().unwrap().get("m").map(String::as_str), Some("c"), "a pinned failure removed the cache pin");
    assert_eq!(shape(&ok("m", &s)).3, ["c", "a", "b"]);
}

#[test]
fn a_pinned_main_role_shows_its_model_and_window_before_the_first_request() {
    let t = start(&["a", "b", "c"]);
    let s = session(&t, None);
    let main = s.config.main_role.clone();
    assert_eq!(s.config.roles[&main].model, "m@b", "main role {main} is pinned");
    let st = s.status();
    assert_eq!(st.model.as_deref(), Some("m"));
    assert_eq!(st.context_window, Some(123456));
}
