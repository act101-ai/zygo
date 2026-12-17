//! PH-15: the plugin proxy stage after `redaction` (plugin host design PH§6.3 row "Proxy stage", PH-C7), the plugin
//! set on each request row (PH§6.8) and the team's stages in `zygo serve` (PH§6.12, D24). Fake upstream on 127.0.0.1,
//! no network; the plugins are components from WAT text; secret samples are built at run time.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::Request;
use axum::response::Response;
use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_config::{load, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_plugin_host::session::Session as PluginSession;
use zygo_plugin_host::testing::component;
use zygo_plugin_host::{GitBuilder, Manifest, PluginSource};
use zygo_proxy::plugin_stage::{team_compiles, SessionStages, TeamPlugins, TeamStages};
use zygo_proxy::redact_stage::RedactLimits;
use zygo_proxy::serve::{self, ServeHandle, ServeOpts};
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, SessionGrant, SessionRequest};
use zygo_proxy::team::new_token;
use zygo_proxy::{Proxy, ProxyHandle};
use zygo_redact::DeadlinePolicy;
use zygo_usage::{plugin_set_id, PluginSetRow, RequestRow, Store};

const M: &str = "anthropic/v1/messages";

// ---- plugins ----

/// What `on-request` gives.
#[derive(Clone, Copy)]
enum Req {
    /// `changed`: the body it got with `"seen_<tag>":1` as its first member.
    Tag(&'static str),
    /// `changed`: this text.
    Fixed(&'static str),
    Pass,
    /// A trap: a fault.
    Trap,
    /// A spin of `SPIN` loop turns (about 10 ms), then as `Tag`.
    Spin(&'static str),
    /// A trap when the body is longer than 400 bytes, else as `Tag`.
    TagTrapBig(&'static str),
}

/// The loop turns of `Req::Spin`: about 10 ms, well under the 50 ms deadline of the stage point.
const SPIN: u32 = 8_000_000;

/// What `on-response` gives.
#[derive(Clone, Copy)]
enum Resp {
    /// `changed`: `seen:` and the first event it got.
    Tag,
    Pass,
}

/// WAT text escaped for a data segment.
fn wat_text(s: &str) -> String {
    s.bytes().map(|b| format!("\\{b:02x}")).collect()
}

/// A core module that exports `proxy-stage`. Memory: return areas at 1024 to 1100, text at 2048, 2560 and 4096, the
/// heap of `cabi_realloc` from 16384, the output of `on-request` at 524288 and of `on-response` at 786432.
fn wat(req: Req, resp: Resp) -> String {
    let (data, on_request) = match req {
        Req::Tag(tag) | Req::Spin(tag) | Req::TagTrapBig(tag) => {
            let pre = match req {
                Req::Spin(_) => format!(
                    "(local.set $i (i32.const {SPIN}))
                     (loop $l (local.set $i (i32.sub (local.get $i) (i32.const 1))) (br_if $l (local.get $i)))"
                ),
                Req::TagTrapBig(_) => "(if (i32.gt_u (local.get 9) (i32.const 400)) (then unreachable))".to_string(),
                _ => String::new(),
            };
            let prefix = format!("{{\"seen_{tag}\":1,");
            let n = prefix.len();
            (
                format!("(data (i32.const 2048) \"{}\")", wat_text(&prefix)),
                format!(
                    "{pre}
                     (memory.copy (i32.const 524288) (i32.const 2048) (i32.const {n}))
                     (memory.copy (i32.const {}) (i32.add (local.get 8) (i32.const 1)) (i32.sub (local.get 9) (i32.const 1)))
                     (i32.store8 (i32.const 1024) (i32.const 1))
                     (i32.store (i32.const 1028) (i32.const 524288))
                     (i32.store (i32.const 1032) (i32.add (i32.const {n}) (i32.sub (local.get 9) (i32.const 1))))
                     (i32.const 1024)",
                    524288 + n
                ),
            )
        }
        Req::Fixed(text) => (
            format!("(data (i32.const 4096) \"{}\")", wat_text(text)),
            format!(
                "(i32.store8 (i32.const 1024) (i32.const 1))
                 (i32.store (i32.const 1028) (i32.const 4096))
                 (i32.store (i32.const 1032) (i32.const {}))
                 (i32.const 1024)",
                text.len()
            ),
        ),
        Req::Pass => (String::new(), "(i32.const 1056)".to_string()),
        Req::Trap => (String::new(), "unreachable".to_string()),
    };
    let on_response = match resp {
        Resp::Tag => "(local.set $ev (i32.load (local.get 5)))
             (local.set $len (i32.load (i32.add (local.get 5) (i32.const 4))))
             (memory.copy (i32.const 786432) (i32.const 2560) (i32.const 5))
             (memory.copy (i32.const 786437) (local.get $ev) (local.get $len))
             (i32.store8 (i32.const 1088) (i32.const 1))
             (i32.store (i32.const 1092) (i32.const 786432))
             (i32.store (i32.const 1096) (i32.add (i32.const 5) (local.get $len)))
             (i32.const 1088)"
            .to_string(),
        Resp::Pass => "(i32.const 1056)".to_string(),
    };
    format!(
        r#"(module
  (memory (export "memory") 16)
  (global $heap (mut i32) (i32.const 16384))
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    (local.set $p (i32.and (i32.sub (i32.add (global.get $heap) (local.get 2)) (i32.const 1)) (i32.sub (i32.const 0) (local.get 2))))
    (global.set $heap (i32.add (local.get $p) (local.get 3)))
    (local.get $p))
  {data}
  (data (i32.const 2560) "seen:")
  (func (export "zygo:host/proxy-stage@1.0.0#on-request")
    (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32) (result i32)
    (local $i i32)
    {on_request})
  (func (export "zygo:host/proxy-stage@1.0.0#on-response")
    (param i32 i32 i32 i32 i32 i32 i32) (result i32)
    (local $ev i32) (local $len i32)
    {on_response})
)"#
    )
}

/// One plugin of a test: its name, its stage behaviour and its `[features]` key.
struct Plugin {
    name: &'static str,
    req: Req,
    resp: Resp,
    toggle: Option<&'static str>,
    /// The manifest key `concurrent`.
    concurrent: bool,
}

fn plugin(name: &'static str, req: Req) -> Plugin {
    Plugin { name, req, resp: Resp::Pass, toggle: None, concurrent: false }
}

fn manifest_text(p: &Plugin) -> String {
    let toggle = p.toggle.map(|t| format!("toggle = \"{t}\"\n")).unwrap_or_default();
    let concurrent = if p.concurrent { "concurrent = true\n" } else { "" };
    format!(
        "name = \"{}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n{toggle}{concurrent}\n[contributes]\nstages = [\"{}-stage\"]\n",
        p.name, p.name
    )
}

fn source(marketplace: &str, p: &Plugin) -> PluginSource {
    let manifest: Manifest = toml::from_str(&manifest_text(p)).unwrap();
    PluginSource { marketplace: marketplace.into(), manifest, wasm: component(&wat(p.req, p.resp)), digest: format!("digest-{}", p.name) }
}

// ---- upstream ----

type Got = Arc<Mutex<Vec<Vec<u8>>>>;

/// A fake upstream on 127.0.0.1:0 with its own runtime thread: records each body; answers `reply` with `ctype`.
struct Upstream {
    addr: SocketAddr,
    got: Got,
    reply: Arc<Mutex<(&'static str, String)>>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

const JSON_REPLY: &str = r#"{"id":"m","type":"message","role":"assistant","content":[],"usage":{"input_tokens":1,"output_tokens":1}}"#;

impl Upstream {
    fn start() -> Upstream {
        let got: Got = Arc::default();
        let reply = Arc::new(Mutex::new(("application/json", JSON_REPLY.to_string())));
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let (g2, r2) = (got.clone(), reply.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                let app = axum::Router::new().fallback(move |req: Request| {
                    let (g3, r3) = (g2.clone(), r2.clone());
                    async move {
                        let body = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap().to_vec();
                        g3.lock().unwrap().push(body);
                        let (ctype, text) = r3.lock().unwrap().clone();
                        Response::builder().status(200).header("content-type", ctype).body(axum::body::Body::from(text)).unwrap()
                    }
                });
                tokio::select! {
                    _ = async { axum::serve(l, app).await } => {}
                    _ = rx => {}
                }
            });
        });
        Upstream { addr, got, reply, _stop: tx }
    }
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }
    fn bodies(&self) -> Vec<Vec<u8>> {
        self.got.lock().unwrap().clone()
    }
    fn sse(&self, text: String) {
        *self.reply.lock().unwrap() = ("text/event-stream", text);
    }
}

// ---- harness ----

const BASE: &str = r#"
[[model]]
id = "test-same"
[model.facts]
context_window = 200000
max_output_tokens = 8192
[[model.route]]
provider = "p"
upstream_model = "test-same"
[provider.p]
base_url = "{URL}"
dialects = ["anthropic"]
"#;

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

/// A pass that must finish never hits its deadline.
fn generous() -> RedactLimits {
    RedactLimits {
        secret: DeadlinePolicy { base: Duration::from_secs(60), per_mib: Duration::ZERO, expire_after_scans: None },
        content_budget: Duration::from_secs(60),
        ..Default::default()
    }
}

struct Local {
    d: TempDir,
    up: Upstream,
    h: ProxyHandle,
}

fn local() -> Local {
    let d = TempDir::new().unwrap();
    let up = Upstream::start();
    std::fs::write(d.path().join("config.toml"), BASE.replace("{URL}", &up.url())).unwrap();
    let cfg = load(&LoadContext { paths: paths(d.path()), repo: None, team: None }).unwrap();
    let o = StartOpts { usage_db: Some(d.path().join("data/usage.db")), redact_limits: Some(generous()), ..Default::default() };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    Local { d, up, h }
}

fn request(plugin_set: Option<String>) -> SessionRequest {
    SessionRequest {
        agent: "claude-code".parse::<Agent>().unwrap(),
        agent_version: "2.1.328".into(),
        profile: None,
        mode: LaunchMode::Key,
        repo: None,
        work: None,
        pane_learn_capture: None,
        learn_capture: None,
        stored_values: Vec::new(),
        known_plugins: Default::default(),
        plugin_set,
    }
}

/// A local session whose launcher wrote `plugins` to `plugins.json` (each a store copy) and gave the set to the proxy.
fn session_with(l: &Local, plugins: &[Plugin]) -> SessionGrant {
    session_with_stages(l, plugins).0
}

/// [`session_with`], and the stages of the session for the pool counts.
fn session_with_stages(l: &Local, plugins: &[Plugin]) -> (SessionGrant, Arc<SessionStages>) {
    let g = l.h.create_session(request(None)).unwrap();
    let paths = paths(l.d.path());
    let sd = SessionDir::new(paths.sessions_dir.join(&g.session));
    std::fs::create_dir_all(&sd.root).unwrap();
    let mut set = ActiveSet::default();
    for p in plugins {
        // A test-build copy outside the plugin store: a folder of the store is checked against the store manifest,
        // which this rig does not write (R10, ec7acc4c; `check_store`, feature test-support).
        let store_dir = l.d.path().join("copies").join("m").join(p.name).join("0.1.0");
        std::fs::create_dir_all(store_dir.join("zygo")).unwrap();
        std::fs::write(store_dir.join("zygo/plugin.toml"), manifest_text(p)).unwrap();
        std::fs::write(store_dir.join("zygo/plugin.wasm"), component(&wat(p.req, p.resp))).unwrap();
        set.plugins.push(ActivePlugin {
            name: p.name.into(),
            marketplace: "m".into(),
            version: "0.1.0".into(),
            digest: format!("digest-{}", p.name),
            interface: 1,
            toggle: p.toggle.map(String::from),
            store_dir,
            config: String::new(),
        });
    }
    set.set_id = "local-set".into();
    set.save(&sd).unwrap();
    let git: GitBuilder = Arc::new(|d: &Path| std::process::Command::new(d.join("no-git")));
    let stages = Arc::new(SessionStages::local(PluginSession::open(&sd, &paths, git), sd.clone()));
    assert!(l.h.plugin_attach().attach_for_test(&g.session, &set.set_id, stages.clone()));
    (g, stages)
}

fn post(url: reqwest::Url, g: &SessionGrant, extra: &[(&str, &str)], body: &[u8]) -> (u16, Vec<u8>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut rb = c
            .post(url.join(M).unwrap())
            .header("x-api-key", g.token.as_str())
            .header("x-zygo-session", g.session.as_str())
            .header("content-type", "application/json");
        for (k, v) in extra {
            rb = rb.header(*k, *v);
        }
        let r = rb.body(body.to_vec()).send().await.unwrap();
        (r.status().as_u16(), r.bytes().await.unwrap().to_vec())
    })
}

fn body(content: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"model": "test-same", "max_tokens": 64, "messages": [{"role": "user", "content": content}]})).unwrap()
}

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The rows of `g` once `n` rows of the proxy were written.
fn rows(l: &Local, g: &SessionGrant, n: u64) -> Vec<RequestRow> {
    assert!(l.h.usage_written(n, Duration::from_secs(5)), "usage rows not written");
    Store::open(&l.d.path().join("data/usage.db")).unwrap().requests_for_session(&g.session).unwrap()
}

// ---- local sessions ----

/// `n` requests of `g` at once, each with the body `bodies[i]`, started together: the status of each.
fn post_together(l: &Local, g: &SessionGrant, bodies: &[Vec<u8>]) -> Vec<u16> {
    let start = std::sync::Barrier::new(bodies.len());
    std::thread::scope(|s| {
        let handles: Vec<_> = bodies
            .iter()
            .map(|b| {
                let (start, url) = (&start, l.h.url());
                s.spawn(move || {
                    start.wait();
                    post(url, g, &[], b).0
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

/// How many bodies at the upstream carry `seen_<tag>`.
fn changed_by(l: &Local, tag: &str) -> usize {
    let key = format!("\"seen_{tag}\":1");
    l.up.bodies().iter().filter(|b| has(b, key.as_bytes())).count()
}

#[test] // D4: a `concurrent` plugin runs on up to 4 instances
fn pool_concurrent_plugin_runs_five_parallel_requests_on_2_to_4_instances() {
    let l = local();
    let (g, stages) = session_with_stages(&l, &[Plugin { concurrent: true, ..plugin("spinner", Req::Spin("s")) }]);
    let bodies: Vec<Vec<u8>> = (0..5).map(|i| body(json!(format!("hi {i}")))).collect();
    assert_eq!(post_together(&l, &g, &bodies), vec![200; 5]);
    let high = stages.pool_high_water("spinner");
    assert!((2..=4).contains(&high), "high water {high}");
    assert_eq!(changed_by(&l, "s"), 5, "each body arrives changed");
}

#[test] // D4: without the key the session has one instance
fn pool_plugin_without_concurrent_runs_on_one_instance() {
    let l = local();
    let (g, stages) = session_with_stages(&l, &[plugin("spinner", Req::Spin("s"))]);
    let bodies: Vec<Vec<u8>> = (0..5).map(|i| body(json!(format!("hi {i}")))).collect();
    assert_eq!(post_together(&l, &g, &bodies), vec![200; 5]);
    assert_eq!(stages.pool_high_water("spinner"), 1);
    assert_eq!(changed_by(&l, "s"), 5, "each body arrives changed");
}

#[test] // D4, PH§6.5: a fault drops its instance, and the pool makes another
fn pool_fault_drops_one_instance_and_the_next_request_runs() {
    let l = local();
    let (g, stages) = session_with_stages(&l, &[Plugin { concurrent: true, ..plugin("fragile", Req::TagTrapBig("f")) }]);
    let big = body(json!("x".repeat(600)));
    let (status, _) = post(l.h.url(), &g, &[], &big);
    assert_eq!(status, 200);
    assert_eq!(l.up.bodies()[0], big, "a fault keeps the body");
    let small = body(json!("hi"));
    let (status, _) = post(l.h.url(), &g, &[], &small);
    assert_eq!(status, 200);
    assert!(has(&l.up.bodies()[1], b"\"seen_f\":1"), "the next request ran");
    assert_eq!(stages.pool_high_water("fragile"), 1);
    let faults = Store::open(&l.d.path().join("data/usage.db")).unwrap().plugin_fault_count(&g.session, "fragile").unwrap();
    assert_eq!(faults, 1);
}

#[test] // PH-C7, PH§6.3
fn a_stage_runs_after_redaction_and_gets_the_redacted_body_never_the_secret() {
    let l = local();
    let g = session_with(&l, &[plugin("tagger", Req::Tag("a"))]);
    let key = ["sk-", "ant-api03-", &"Ab1_".repeat(24)].concat();
    let sent = body(json!([{"type": "tool_result", "tool_use_id": "t1", "content": format!("env: {key} end")}]));
    let (status, _) = post(l.h.url(), &g, &[], &sent);
    assert_eq!(status, 200);
    let up = &l.up.bodies()[0];
    let v: Value = serde_json::from_slice(up).unwrap();
    // The plugin's change reached the upstream, so the plugin ran; it changed the redacted body.
    assert_eq!(v["seen_a"], 1);
    let redacted = format!("env: [{}:anthropic_api_key] end", "REDACTED");
    assert_eq!(v["messages"][0]["content"][0]["content"], redacted.as_str());
    assert!(!has(up, key.as_bytes()), "the secret reached the upstream through the plugin");
}

#[test] // PH§6.3: `changed`
fn a_changed_body_goes_upstream() {
    let l = local();
    let new = r#"{"model":"test-same","max_tokens":64,"messages":[{"role":"user","content":"from the plugin"}]}"#;
    let g = session_with(&l, &[plugin("changer", Req::Fixed(new))]);
    let (status, _) = post(l.h.url(), &g, &[], &body(json!("hi")));
    assert_eq!(status, 200);
    let v: Value = serde_json::from_slice(&l.up.bodies()[0]).unwrap();
    assert_eq!(v, serde_json::from_str::<Value>(new).unwrap());
}

#[test] // PH§6.3: `pass`
fn a_pass_leaves_the_body_unchanged() {
    let l = local();
    let g = session_with(&l, &[plugin("passer", Req::Pass)]);
    let sent = body(json!("hi"));
    let (status, _) = post(l.h.url(), &g, &[], &sent);
    assert_eq!(status, 200);
    assert_eq!(l.up.bodies()[0], sent, "a pass sends the body as received");
}

#[test] // PH§6.5: a fault is an absent contribution
fn a_stage_fault_passes_the_body_unchanged_and_counts_one_fault() {
    let l = local();
    let g = session_with(&l, &[plugin("trapper", Req::Trap)]);
    let sent = body(json!("hi"));
    let (status, _) = post(l.h.url(), &g, &[], &sent);
    assert_eq!(status, 200);
    assert_eq!(l.up.bodies()[0], sent);
    let faults = Store::open(&l.d.path().join("data/usage.db")).unwrap().plugin_fault_count(&g.session, "trapper").unwrap();
    assert_eq!(faults, 1);
}

#[test] // PH§6.3: `on-response(resp-meta, events)`
fn on_response_sees_the_response_events() {
    let l = local();
    let g = session_with(&l, &[Plugin { name: "watcher", req: Req::Pass, resp: Resp::Tag, toggle: None, concurrent: false }]);
    let events = [
        json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant", "content": [], "model": "test-same", "usage": {"input_tokens": 1, "output_tokens": 0}}}),
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}),
        json!({"type": "message_stop"}),
    ];
    let text: String = events.iter().map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap())).collect();
    l.up.sse(text);
    let mut sent: Value = serde_json::from_slice(&body(json!("hi"))).unwrap();
    sent["stream"] = json!(true);
    let (status, got) = post(l.h.url(), &g, &[], &serde_json::to_vec(&sent).unwrap());
    assert_eq!(status, 200);
    let got = String::from_utf8(got).unwrap();
    for t in ["message_start", "message_delta", "message_stop"] {
        assert!(got.contains(&format!("seen:event: {t}\n")), "{got}");
    }
    assert!(got.contains("seen:data: {\"type\":\"message_stop\"}\n"), "{got}");
}

#[test] // PH§6.8: the proxy writes the set on each request row; no set is null
fn each_request_row_holds_the_session_set_id_and_no_set_writes_null() {
    let l = local();
    let with = l.h.create_session(request(Some("set-1".into()))).unwrap();
    let without = l.h.create_session(request(None)).unwrap();
    let attached = session_with(&l, &[plugin("passer", Req::Pass)]);
    for g in [&with, &without, &attached] {
        assert_eq!(post(l.h.url(), g, &[], &body(json!("hi"))).0, 200);
    }
    let set = |g: &SessionGrant| rows(&l, g, 3).into_iter().map(|r| r.plugin_set).collect::<Vec<_>>();
    assert_eq!(set(&with), [Some("set-1".to_string())]);
    assert_eq!(set(&without), [None]);
    assert_eq!(set(&attached), [Some("local-set".to_string())]);
}

// ---- serve mode ----

const SERVE: &str = r#"
[serve]
tokens = [{ label = "alice", sha256 = "{ALICE}" }]

[[marketplace]]
name = "team"
source = "github:example/agent-plugins"
ref = "v1.4.0"
commit = "4f2c4f2c4f2c4f2c4f2c4f2c4f2c4f2c4f2c4f2c"

[plugins]
enable = [{ENABLE}]
"#;

struct Srv {
    d: TempDir,
    up: Upstream,
    h: ServeHandle,
    token: String,
}

/// The team's plugins of the test: each `team:<name>` of `[plugins] enable` that names one.
fn team_plugin(name: &str) -> Option<Plugin> {
    match name {
        "team:team-a" => Some(plugin("team-a", Req::Tag("team_a"))),
        "team:team-b" => Some(plugin("team-b", Req::Tag("team_b"))),
        "team:team-count" => Some(plugin("team-count", Req::Tag("team_count"))),
        "team:team-bad" => Some(plugin("team-bad", Req::Pass)),
        _ => None,
    }
}

/// The source of a team plugin; `team-bad` holds bytes that are no component.
fn team_source(p: &Plugin) -> PluginSource {
    let mut s = source("team", p);
    if p.name == "team-bad" {
        s.wasm = b"not a component".to_vec();
    }
    s
}

fn serve_config(d: &Path, up: &Upstream, hash: &str, enable: &[&str]) {
    let enable = enable.iter().map(|e| format!("\"{e}\"")).collect::<Vec<_>>().join(", ");
    let text = SERVE.replace("{ALICE}", hash).replace("{ENABLE}", &enable) + &BASE.replace("{URL}", &up.url());
    std::fs::write(d.join("config.toml"), text).unwrap();
}

fn serve_with(enable: &[&str]) -> Srv {
    let d = TempDir::new().unwrap();
    let up = Upstream::start();
    let (token, hash) = new_token();
    serve_config(d.path(), &up, &hash, enable);
    let ctx = LoadContext { paths: paths(d.path()), repo: None, team: None };
    let loader: TeamPlugins =
        Arc::new(|cfg: &Merged| cfg.config.plugins.enable.iter().filter_map(|id| team_plugin(id)).map(|p| team_source(&p)).collect());
    let h = serve::start(ServeOpts {
        listen: "127.0.0.1:0".into(),
        tls: None,
        config_file: d.path().join("config.toml"),
        load: Arc::new(move || Ok(load(&ctx)?)),
        report: Arc::new(|_: &str| {}),
        pid_file: None,
        signals: false,
        start: StartOpts {
            usage_db: Some(d.path().join("data/usage.db")),
            redact_limits: Some(generous()),
            team_plugins: Some(loader),
            ..Default::default()
        },
    })
    .unwrap();
    Srv { d, up, h, token }
}

fn team_session(s: &Srv, extra: Option<(&str, Value)>) -> (u16, Vec<u8>) {
    let mut v = json!({"agent": "claude-code", "agent_version": "2.1.328", "profile": null, "mode": "key", "repo": null, "work": null});
    if let Some((k, x)) = extra {
        v[k] = x;
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let r = c
            .post(s.h.url().join("v1/zygo/sessions").unwrap())
            .header("authorization", format!("Bearer {}", s.token))
            .header("content-type", "application/json")
            .body(serde_json::to_vec(&v).unwrap())
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.bytes().await.unwrap().to_vec())
    })
}

fn team_grant(s: &Srv) -> SessionGrant {
    let (status, b) = team_session(s, None);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&b));
    serde_json::from_slice(&b).unwrap()
}

fn set_id_of(names: &[&str]) -> String {
    let rows: Vec<PluginSetRow> =
        names.iter().map(|n| PluginSetRow { plugin: n.to_string(), version: "0.1.0".into(), digest: format!("digest-{n}"), interface: 1 }).collect();
    plugin_set_id(&rows)
}

/// The rows of `g` on the server, after its queued rows.
fn team_rows(s: &Srv, g: &SessionGrant) -> Vec<Value> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let b = rt.block_on(async {
        let c = reqwest::Client::builder().no_proxy().build().unwrap();
        let url = s.h.url().join(&format!("v1/zygo/sessions/{}/requests", g.session)).unwrap();
        c.get(url).header("authorization", format!("Bearer {}", s.token)).send().await.unwrap().bytes().await.unwrap().to_vec()
    });
    serde_json::from_slice::<Value>(&b).unwrap()["requests"].as_array().unwrap().clone()
}

#[test] // PH§6.12, D24
fn a_server_runs_the_stages_of_the_team_plugins_and_none_of_a_user_plugin() {
    let s = serve_with(&["team:team-a"]);
    // A user's own plugin set does not reach the server: the session request refuses the field.
    let (status, _) = team_session(&s, Some(("plugin_set", json!("user-set"))));
    assert_eq!(status, 400);
    let g = team_grant(&s);
    assert_eq!(post(s.h.url(), &g, &[], &body(json!("hi"))).0, 200);
    let v: Value = serde_json::from_slice(&s.up.bodies()[0]).unwrap();
    let seen: Vec<&String> = v.as_object().unwrap().keys().filter(|k| k.starts_with("seen_")).collect();
    assert_eq!(seen, ["seen_team_a"], "only the team's stage ran");
    let rows = team_rows(&s, &g);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["plugin_set"], set_id_of(&["team-a"]).as_str());
    assert!(s.d.path().join("data/usage.db").is_file());
}

#[test] // PH§6.12, PH§3 (no hot reload): a reload applies at the next session
fn a_server_reload_with_a_changed_team_plugin_list_applies_at_the_next_session() {
    let s = serve_with(&["team:team-a"]);
    let before = team_grant(&s);
    let hash = {
        let text = std::fs::read_to_string(s.d.path().join("config.toml")).unwrap();
        let i = text.find("sha256 = \"").unwrap() + "sha256 = \"".len();
        text[i..i + 64].to_string()
    };
    serve_config(s.d.path(), &s.up, &hash, &["team:team-b"]);
    s.h.reload().unwrap();
    let after = team_grant(&s);
    assert_eq!(post(s.h.url(), &before, &[], &body(json!("hi"))).0, 200);
    assert_eq!(post(s.h.url(), &after, &[], &body(json!("hi"))).0, 200);
    let seen = |b: &[u8]| -> Vec<String> {
        let v: Value = serde_json::from_slice(b).unwrap();
        v.as_object().unwrap().keys().filter(|k| k.starts_with("seen_")).cloned().collect()
    };
    let bodies = s.up.bodies();
    assert_eq!(seen(&bodies[0]), ["seen_team_a"], "the session from before the reload keeps its stages");
    assert_eq!(seen(&bodies[1]), ["seen_team_b"], "the next session gets the new list");
    assert_eq!(team_rows(&s, &before)[0]["plugin_set"], set_id_of(&["team-a"]).as_str());
    assert_eq!(team_rows(&s, &after)[0]["plugin_set"], set_id_of(&["team-b"]).as_str());
}

#[test] // D8: one compile of a team component for all the sessions of a served config
fn two_team_sessions_compile_each_team_component_once() {
    let s = serve_with(&["team:team-count"]);
    let (a, b) = (team_grant(&s), team_grant(&s));
    for g in [&a, &b] {
        assert_eq!(post(s.h.url(), g, &[], &body(json!("hi"))).0, 200);
    }
    for got in s.up.bodies() {
        let v: Value = serde_json::from_slice(&got).unwrap();
        assert!(v.get("seen_team_count").is_some(), "the team stage ran in each session");
    }
    assert_eq!(team_compiles("digest-team-count"), 1);
}

#[test] // D8: a team component that does not compile is refused, with its line, in each session
fn a_team_component_that_does_not_compile_gives_its_refusal_in_each_session() {
    let d = TempDir::new().unwrap();
    let up = Upstream::start();
    let (_, hash) = new_token();
    serve_config(d.path(), &up, &hash, &["team:team-bad"]);
    let m = load(&LoadContext { paths: paths(d.path()), repo: None, team: None }).unwrap();
    let loader: TeamPlugins =
        Arc::new(|cfg: &Merged| cfg.config.plugins.enable.iter().filter_map(|id| team_plugin(id)).map(|p| team_source(&p)).collect());
    let t = TeamStages::load(&loader, &m, None);
    let lines: Vec<Vec<String>> = ["s1", "s2"].iter().map(|id| t.session_for_test(id, None).unwrap().refusals()).collect();
    assert_eq!(lines[0].len(), 1, "{lines:?}");
    assert!(lines[0][0].contains("not a valid component"), "{lines:?}");
    assert_eq!(lines[0], lines[1]);
    assert_eq!(team_compiles("digest-team-bad"), 1);
}
