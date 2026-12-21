//! N33: the OpenCode adapter (§8.3, §8.7, §15.3) and its hook payloads. No process-environment change.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use zygo_config::schema::CustomRole;
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::hook::{HookInput, HookOutput};
use zygo_core::module::tools::{PLAN_STATUS, SERVER};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_hooks::session_text::mechanics;
use zygo_launch::client::opencode::OpenCode;
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, PluginValue};
use zygo_proxy::client::WindowArg;
use zygo_proxy::session::SessionConfig;
use zygo_work::hooks::HookCtx;

fn fixture(rel: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode").join(rel);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// OpenCode's hook input function, read from its descriptor (`ClientSpec::hook_input`).
fn normalize(v: Value) -> Value {
    ("opencode".parse::<Agent>().unwrap().spec().hook_input)(v)
}

fn hook_input(v: &Value) -> HookInput {
    HookInput::parse("opencode".parse::<Agent>().unwrap(), v.to_string().as_bytes()).unwrap()
}

fn session(dir: &Path) -> SessionDir {
    let sd = SessionDir::new(dir.join("s"));
    sd.create().unwrap();
    view().save(&sd).unwrap();
    sd
}

fn view() -> SessionView {
    SessionView {
        session: "S1".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        role_prompt: None,
        user_prompt: None,
        profile: None,
        profile_prompt: None,
        work_item: None,
        legend: vec![],
        disabled_roles: vec![],
        work_units: false,
        results: true,
        compact_tool: true,
        navigation: false,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
}

// ---- Task 1: normalize and the hooks on the fixtures ----

fn before(tool: &str, args: Value) -> Value {
    json!({"input": {"tool": tool, "sessionID": "s", "callID": "c"}, "output": {"args": args}, "cwd": "/r"})
}

/// The V2 plugin's `execute.after` payload (V§6.4.5) of the recorded `shell` call of `plugin-hooks.json`.
fn shell_after() -> Value {
    let e = fixture("plugin-hooks.json")["tool.execute.after"]["first"]["event"].clone();
    json!({"input": {"tool": e["tool"], "sessionID": e["sessionID"], "callID": e["id"], "agent": e["agent"], "args": e["input"], "status": e["status"]},
           "output": {"output": e["result"]["output"]["output"]}})
}

#[test]
fn normalize_maps_tool_and_argument_names() {
    for (tool, want) in [
        ("bash", "Bash"),
        ("read", "Read"),
        ("edit", "Edit"),
        ("write", "Write"),
        ("grep", "Grep"),
        ("glob", "Glob"),
        ("webfetch", "webfetch"),
        ("zygo_compact", "zygo_compact"),
    ] {
        assert_eq!(normalize(before(tool, json!({})))["tool_name"], want, "{tool}");
    }
    let n = normalize(before("edit", json!({"filePath":"/r/a.rs","oldString":"a","newString":"b"})));
    assert_eq!(n["tool_input"], json!({"file_path":"/r/a.rs","old_string":"a","new_string":"b"}));
    let n = normalize(before("read", json!({"filePath":"/r/a.rs","limit":5})));
    assert_eq!(n["tool_input"], json!({"file_path":"/r/a.rs","limit":5}));
    let n = normalize(before("write", json!({"filePath":"/r/a.rs","content":"c"})));
    assert_eq!(n["tool_input"], json!({"file_path":"/r/a.rs","content":"c"}));
    assert_eq!(n["cwd"], "/r");
    assert_eq!(n["hook_event_name"], "PreToolUse");
}

#[test]
fn normalize_after_trims_supported_tools_and_skips_others() {
    let v = json!({"input": {"tool": "read", "args": {"filePath": "/r/a.rs"}}, "output": {"title": "t", "output": "text"}});
    let n = normalize(v);
    assert_eq!(n["tool_name"], "Read");
    assert_eq!(n["hook_event_name"], "PostToolUse");
    assert_eq!(n["tool_input"], json!({"file_path": "/r/a.rs"}));
    assert_eq!(n["tool_response"], json!({"type": "text", "file": {"content": "text"}}));

    let grep = normalize(json!({"input": {"tool": "grep", "args": {}}, "output": {"output": "hit"}}));
    assert_eq!(grep["tool_response"], json!({"mode": "content", "content": "hit"}));

    let glob = normalize(json!({"input": {"tool": "glob", "args": {}}, "output": {"output": "a.rs\nb.rs"}}));
    assert_eq!(glob["tool_response"], json!({"filenames": ["a.rs", "b.rs"], "numFiles": 2}));

    let list = normalize(json!({"input": {"tool": "list", "args": {}}, "output": {"output": "src/\ncrates/"}}));
    assert_eq!(list["tool_name"], "Glob");
    assert_eq!(list["tool_response"], json!({"filenames": ["src/", "crates/"], "numFiles": 2}));

    let fetch = normalize(json!({"input": {"tool": "webfetch", "args": {}}, "output": {"output": "<html>"}}));
    assert_eq!(fetch["tool_response"], json!({"result": "<html>"}));

    let edit = normalize(json!({"input": {"tool": "edit", "args": {"filePath": "/r/a.rs"}}, "output": {"output": "ok"}}));
    assert!(edit.get("tool_response").is_none());
}

#[test]
fn subagent_max_turns_writes_steps_on_opencode_subagents() {
    let fx = fx();
    let mut c = ctx(&fx, |_| {});
    let mut cfg = (*c.cfg).clone();
    cfg.config.limits.subagent_max_turns = 12;
    c.cfg = Arc::new(cfg);
    let (_, out) = built(&c);
    assert!(out["agents"]["build"].get("steps").is_none(), "primary agent build must not get steps");
    assert!(out["agents"]["plan"].get("steps").is_none(), "primary agent plan must not get steps");
    assert_eq!(out["agents"]["general"]["steps"], 12);
    assert_eq!(out["agents"]["explore"]["steps"], 12);
    assert_eq!(out["agents"]["zygo-code"]["steps"], 12);
    assert_eq!(out["agents"]["zygo-read"]["steps"], 12);
}

/// The `after` bash fixture whose output is large: distinct plain lines, so no O§7.3 step 1-4 changes it and the
/// §10.1 size view applies.
fn big_after() -> Value {
    let mut p = shell_after();
    p["output"]["output"] = json!((0..20_000).map(|i| format!("x {i:05}\n")).collect::<String>());
    p
}

fn marker_text() -> String {
    format!("[REDACTED:{}]", "k1")
}

fn guard_ctx<'a>(sd: &'a SessionDir, db: PathBuf, config: &'a dyn Fn(&Path) -> Option<zygo_config::Merged>) -> HookCtx<'a> {
    fn no_item(_: &Path, _: &zygo_config::Merged) -> Option<zygo_work::WorkItem> {
        None
    }
    fn quiet(_: &str) {}
    HookCtx { session_dir: sd, session: "S1".into(), usage_db: db, now: 1000, config, item: &no_item, warn: &quiet, temp_roots: vec![] }
}

fn no_config(_: &Path) -> Option<zygo_config::Merged> {
    None
}

#[test]
fn hooks_on_fixtures_give_the_specified_output() {
    let t = tempfile::tempdir().unwrap();
    let sd = session(t.path());
    let db = t.path().join("usage.db");
    let out = zygo_hooks::trim::trim_in(&hook_input(&big_after()), &sd, &db).unwrap();
    let HookOutput::Json(v) = out else { panic!("trim gave no JSON") };
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    let stdout = v["hookSpecificOutput"]["updatedToolOutput"]["stdout"].as_str().unwrap();
    assert!(stdout.contains("[zygo trimmed this output: "), "{stdout}");
    assert_eq!(std::fs::read_dir(sd.results()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".json")).count(), 1);

    let ctx = guard_ctx(&sd, db, &no_config);
    let want = json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"`[REDACTED:<id>]` marks a secret zygo removed; never write it into a file."}});
    for (tool, args) in
        [("write", json!({"filePath":"/r/a.rs","content":marker_text()})), ("edit", json!({"filePath":"/r/a.rs","newString":marker_text()}))]
    {
        let p = before(tool, args);
        let HookOutput::Json(got) = zygo_work::guards::run_with(&hook_input(&p), &ctx).unwrap() else { panic!("{tool}: no JSON") };
        assert_eq!(got, want, "{tool}");
    }
}

#[test]
fn hooks_never_break_opencode() {
    let t = tempfile::tempdir().unwrap();
    let sd = session(t.path());
    let db = t.path().join("usage.db");
    let ctx = guard_ctx(&sd, db.clone(), &no_config);
    type Hook<'a> = Box<dyn Fn(&[u8]) -> anyhow::Result<HookOutput> + 'a>;
    let trim: Hook = Box::new(|b| zygo_hooks::trim::trim_in(&HookInput::parse("opencode".parse::<Agent>().unwrap(), b)?, &sd, &db));
    let guard: Hook = Box::new(|b| zygo_work::guards::run_with(&HookInput::parse("opencode".parse::<Agent>().unwrap(), b)?, &ctx));
    for h in [&trim, &guard] {
        for bad in [&b"not json"[..], b""] {
            assert_eq!(zygo_core::hook::guarded(h, bad), (String::new(), 0));
        }
    }
    let plain = big_after();
    let mut extra = plain.clone();
    extra["zz"] = json!(1);
    extra["input"]["future"] = json!([1]);
    extra["output"]["future"] = json!([1]);
    let (a, _) = zygo_core::hook::guarded(&trim, plain.to_string().as_bytes());
    let (b, _) = zygo_core::hook::guarded(&trim, extra.to_string().as_bytes());
    assert!(!a.is_empty());
    assert_eq!(a.len(), b.len());
}

// ---- Task 2: the adapter and the inline config ----

struct Fx {
    _t: tempfile::TempDir,
    root: PathBuf,
    paths: Paths,
}

fn fx() -> Fx {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let h = root.join("home");
    let paths = Paths {
        config_file: h.join("config.toml"),
        cache_dir: h.join("cache"),
        data_dir: h.join("data"),
        sessions_dir: h.join("cache/sessions"),
        marketplaces_dir: h.join("cache/marketplaces"),
        plugin_store: h.join("data/plugins"),
        approvals_file: h.join("data/approvals.toml"),
        usage_db: h.join("data/usage.db"),
    };
    std::fs::create_dir_all(&h).unwrap();
    Fx { _t: t, root, paths }
}

/// The built-in layer without its marketplace (no network).
fn builtin() -> toml::Table {
    let mut t = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    t.remove("marketplace");
    t
}

fn ctx(fx: &Fx, f: impl FnOnce(&mut LaunchCtx)) -> LaunchCtx {
    let cfg = Arc::new(load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, builtin()).unwrap());
    let sd = SessionDir::new(fx.paths.sessions_dir.join("S1"));
    sd.create().unwrap();
    let v = view();
    v.save(&sd).unwrap();
    let config = SessionConfig {
        main_role: cfg.config.main_role.clone(),
        roles: cfg.config.role.clone(),
        custom_roles: BTreeMap::new(),
        models: vec![],
        guards: cfg.config.guards.clone(),
    };
    let mut c = LaunchCtx {
        agent: "opencode".parse::<Agent>().unwrap(),
        program: PathBuf::from("opencode"),
        agent_version: "1.18.16".into(),
        cfg,
        profile: None,
        session: "S1".into(),
        session_dir: sd,
        transport: zygo_core::Transport::Proxy,
        proxy: Some(zygo_launch::adapter::ProxyConnection {
            url: "http://127.0.0.1:4/".parse().unwrap(),
            token: format!("tok-{}", 42),
            mode: zygo_proxy::session::LaunchMode::Key,
        }),
        config,
        role_effort: Default::default(),
        view: v,
        effective_role: Some("lead".into()),
        repo: None,
        work: None,
        plugins: PluginValue::none(),
        args: vec![],
        yolo: false,
        compact: None,
        cwd: fx.root.join("work"),
        repo_root: None,
        env: Env(vec![("HOME".into(), fx.root.join("home").into_os_string())]),
        paths: fx.paths.clone(),
    };
    f(&mut c);
    c
}

fn oc() -> OpenCode {
    OpenCode { zygo: PathBuf::from("/opt/zy go/zygo") }
}

fn config_of(spec: &ChildSpec) -> Value {
    let (_, text) = spec.env.iter().find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT").expect("OPENCODE_CONFIG_CONTENT");
    serde_json::from_str(text).unwrap()
}

fn built(ctx: &LaunchCtx) -> (ChildSpec, Value) {
    let spec = oc().build(ctx).unwrap();
    let cfg = config_of(&spec);
    (spec, cfg)
}

struct StubModel;

impl jsonschema::Retrieve for StubModel {
    fn retrieve(&self, _uri: &jsonschema::Uri<String>) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Ok(json!({"$defs": {"Model": {"type": "string"}}}))
    }
}

fn validator() -> jsonschema::Validator {
    let s = fixture("config-schema.json");
    jsonschema::options().with_retriever(StubModel).build(&s["schema"]).unwrap()
}

fn assert_valid(cfg: &Value) {
    let v = validator();
    let errs: Vec<String> = v.iter_errors(cfg).map(|e| format!("{e} at {}", e.instance_path())).collect();
    assert!(errs.is_empty(), "{errs:?}");
}

fn lead_model(c: &mut LaunchCtx) -> &mut zygo_config::schema::ModelRow {
    let id = c.config.roles["lead"].model.clone();
    Arc::make_mut(&mut c.cfg).config.catalog.0.iter_mut().find(|m| m.id == id).unwrap()
}

fn picked(args: &[&str]) -> Option<String> {
    oc().picked_model(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn picked_model_table() {
    assert_eq!(picked(&[]), None);
    for a in [&["-m", "zygo/code"][..], &["--model", "zygo/code"], &["--model=zygo/code"]] {
        assert_eq!(picked(a).as_deref(), Some("code"), "{a:?}");
    }
    assert_eq!(picked(&["-m", "anthropic/claude-x"]).as_deref(), Some("anthropic/claude-x"));
    for (agent, role) in [("build", "lead"), ("plan", "plan"), ("general", "code"), ("explore", "read"), ("zygo-review", "review"), ("mine", "mine")]
    {
        assert_eq!(picked(&["--agent", agent]).as_deref(), Some(role), "{agent}");
    }
    assert_eq!(picked(&["--agent=zygo-review"]).as_deref(), Some("review"));
    assert_eq!(picked(&["-m", "zygo/code", "--agent", "plan"]).as_deref(), Some("code"));
    assert_eq!(picked(&["run", "--", "-m", "zygo/code"]), None);
}

#[test]
fn inline_config_values() {
    let fx = fx();
    let c = ctx(&fx, |_| {});
    let (_, cfg) = built(&c);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["$schema"], "https://opencode.ai/config.json");
    let p = &cfg["providers"]["zygo"];
    assert_eq!(p["package"], "aisdk:@ai-sdk/anthropic");
    assert_eq!(p["settings"]["baseURL"], "http://127.0.0.1:4/anthropic/v1");
    assert_token_key(&p["settings"]["apiKey"], &fx);
    assert_eq!(p["headers"], json!({"X-Zygo-Session": "S1", "X-Zygo-Agent-Version": "1.18.16"}));
    let roles: BTreeSet<&str> = c.config.roles.keys().map(String::as_str).collect();
    let keys: BTreeSet<&str> = p["models"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, roles);
    assert_eq!(
        cfg["mcp"]["servers"]["zygo"],
        json!({"type": "local", "command": ["/opt/zy go/zygo", "mcp", "--agent", "opencode"], "codemode": false, "protocol": "legacy"})
    );

    let c = ctx(&fx, |c| c.agent_version = String::new());
    assert!(built(&c).1["providers"]["zygo"]["headers"].get("X-Zygo-Agent-Version").is_none());

    let c = ctx(&fx, |c| {
        c.repo = Some("example.invalid/a/b".into());
        c.work = Some(zygo_work::WorkItem {
            source: "src".into(),
            id: "7".into(),
            title: None,
            url: None,
            status: None,
            check_hint: None,
            files_hint: vec![],
            lookup_failed: None,
        });
    });
    let h = built(&c).1["providers"]["zygo"]["headers"].clone();
    assert_eq!(h["X-Zygo-Repo"], "example.invalid/a/b");
    assert_eq!(h["X-Zygo-Work"], "src:7");
}

#[test]
fn opencode_token_is_only_a_file_reference() {
    let fx = fx();
    let c = ctx(&fx, |c| c.proxy.as_mut().unwrap().token = format!("oc1-{}-{}", "probe", 7)); // distinct from any path text
    let (spec, cfg) = built(&c);
    assert_token_key(&cfg["providers"]["zygo"]["settings"]["apiKey"], &fx);
    assert!(spec.env.iter().all(|(_, v)| !v.contains(&c.proxy.as_ref().unwrap().token)), "env");
    assert!(spec.args.iter().all(|a| !a.contains(&c.proxy.as_ref().unwrap().token)), "args");
    for (rel, text) in files_under(&c.session_dir.root.join("opencode")) {
        assert!(!text.contains(&c.proxy.as_ref().unwrap().token), "{rel}");
    }
}

#[test]
fn inline_config_limits_providers_to_zygo() {
    let fx = fx();
    let (_, cfg) = built(&ctx(&fx, |_| {}));
    // V§6.2.1: `policies` denies each provider and allows `zygo`; no `enabled_providers`, no `disabled_providers`.
    assert_eq!(
        cfg["policies"],
        json!([{"action": "provider.use", "resource": "*", "effect": "deny"}, {"action": "provider.use", "resource": "zygo", "effect": "allow"}])
    );
    assert!(cfg.get("enabled_providers").is_none() && cfg.get("disabled_providers").is_none());
    assert_eq!(cfg["providers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["zygo"]);
}

/// The key of the fixture's session `S1`: `{file:<root>/home/cache/sessions/S1/token}`, written out literally on
/// unix; on Windows only its `/` form is checked here (the `\` to `/` change has literal cases in `src/opencode.rs`).
fn assert_token_key(key: &Value, fx: &Fx) {
    let k = key.as_str().expect("apiKey is a string");
    if cfg!(windows) {
        assert!(k.starts_with("{file:") && k.ends_with("/home/cache/sessions/S1/token}") && !k.contains('\\'), "{k}");
    } else {
        assert_eq!(k, format!("{{file:{}/home/cache/sessions/S1/token}}", fx.root.to_str().unwrap()));
    }
}

#[test]
fn a_token_path_that_breaks_the_file_reference_is_refused() {
    let mut bad = vec!["a}b", "a{b", "a\nb", "a\tb", "a\u{1}b", "a\u{7f}b"];
    if cfg!(unix) {
        bad.extend(["a\"b", "a\\b"]);
    }
    for b in bad {
        let fx = fx();
        let c = ctx(&fx, |c| c.session_dir = SessionDir::new(fx.root.join(b)));
        let e = oc().build(&c).err().expect(b).to_string();
        assert!(e.contains("cannot reference the session token file"), "{b:?}: {e}");
        assert!(!fx.root.join(b).exists(), "{b:?}: nothing is written before the refusal");
    }
}

/// A relative session dir resolves against the process's working directory, so the refusal runs in a child
/// process (`not_absolute_child`) whose working directory is a temp dir; nothing may appear there.
#[test]
fn a_token_path_that_is_not_absolute_is_refused() {
    let fx = fx();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "not_absolute_child", "--ignored", "--nocapture", "--test-threads=1"])
        .env("ZYGO_TEST_REL", "1")
        .current_dir(&fx.root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && stdout.contains("1 passed"), "{stdout}{}", String::from_utf8_lossy(&out.stderr));
    let found: Vec<String> = std::fs::read_dir(&fx.root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(found, ["home"], "nothing is written before the refusal");
}

#[test]
#[ignore]
fn not_absolute_child() {
    if std::env::var_os("ZYGO_TEST_REL").is_none() {
        return;
    }
    for rel in ["rel/S1", "~/S1"] {
        let fx = fx();
        let c = ctx(&fx, |c| c.session_dir = SessionDir::new(PathBuf::from(rel)));
        let e = oc().build(&c).err().expect(rel).to_string();
        assert!(e.contains("cannot reference the session token file") && e.contains("not absolute"), "{rel}: {e}");
        assert!(!Path::new(rel).exists(), "{rel}: nothing is written before the refusal");
    }
}

#[test]
fn small_model_follows_read() {
    let fx = fx();
    assert_eq!(built(&ctx(&fx, |_| {})).1["agents"]["title"]["model"], "zygo/read#medium");
    let c = ctx(&fx, |c| {
        c.config.roles.remove("read");
    });
    assert_eq!(built(&c).1["agents"]["title"]["model"], "zygo/lead#medium");
}

#[test]
fn model_limits() {
    let fx = fx();
    let limit = |c: &LaunchCtx| built(c).1["providers"]["zygo"]["models"]["lead"]["limit"].clone();
    let c = ctx(&fx, |c| {
        let m = lead_model(c);
        m.soft_context_window = Some(600_000);
        let f = m.facts.as_mut().unwrap();
        f.context_window = 1_000_000;
        f.max_output_tokens = 64_000;
    });
    assert_eq!(limit(&c), json!({"context": 600000, "output": 64000}));
    let c = ctx(&fx, |c| {
        let m = lead_model(c);
        m.soft_context_window = None;
        let f = m.facts.as_mut().unwrap();
        f.context_window = 1_000_000;
        f.max_output_tokens = 64_000;
    });
    assert_eq!(limit(&c), json!({"context": 1000000, "output": 64000}));
    let c = ctx(&fx, |c| {
        lead_model(c).facts.as_mut().unwrap().max_output_tokens = 0;
    });
    assert_eq!(limit(&c)["output"], 0);
    assert_valid(&built(&c).1);
    let c = ctx(&fx, |c| c.config.roles.get_mut("lead").unwrap().model = "no-such-model".into());
    assert_eq!(limit(&c), json!({"context": 200000, "output": 0}));
}

#[test]
fn compact_flag_sets_the_window() {
    let fx = fx();
    let limit = |w| {
        built(&ctx(&fx, |c| {
            let m = lead_model(c);
            m.soft_context_window = Some(600_000);
            m.facts.as_mut().unwrap().context_window = 1_000_000;
            c.compact = Some(w);
        }))
        .1["providers"]["zygo"]["models"]["lead"]["limit"]["context"]
            .clone()
    };
    assert_eq!(limit(WindowArg::Tokens(500_000)), 500000);
    assert_eq!(limit(WindowArg::Tokens(5_000_000)), 1000000);
    assert_eq!(limit(WindowArg::Off), 1000000);
}

#[test]
fn agents_map_to_roles() {
    let fx = fx();
    let ro = CustomRole { model: "claude-sonnet-5-5".into(), description: "read only".into(), prompt: "P".into(), writes: false };
    let rw = CustomRole { model: "claude-sonnet-5-5".into(), description: "writer".into(), prompt: "Q".into(), writes: true };
    let c = ctx(&fx, |c| {
        c.config.custom_roles.insert("ro".into(), ro.clone());
        c.config.custom_roles.insert("rw".into(), rw.clone());
    });
    let (_, cfg) = built(&c);
    let a = &cfg["agents"];
    for (name, role) in [("build", "lead"), ("plan", "plan"), ("general", "code"), ("explore", "read")] {
        assert_eq!(a[name]["model"], format!("zygo/{role}#medium"), "{name}");
    }
    for (r, role) in &c.config.roles {
        let key = format!("zygo-{r}");
        if *r == c.config.main_role {
            assert!(a.get(&key).is_none(), "{key}");
            continue;
        }
        // ST4 verified (SX-10, T§7.2 item 3): `system` is the role prompt only.
        let model = format!("zygo/{r}#{}", zygo_core::RoleEffort::default_for(r).as_str());
        let mut want = json!({"mode": "subagent", "description": role.description, "system": role.prompt, "model": model});
        if !role.writes {
            want["permissions"] = deny();
        }
        assert_eq!(a[&key], want, "{key}");
    }
    assert_eq!(a["zygo-ro"]["permissions"], deny());
    assert!(a["zygo-rw"].get("permissions").is_none());
    let c = ctx(&fx, |c| {
        c.config.roles.remove("review");
    });
    let (_, cfg) = built(&c);
    assert!(cfg["agents"].get("zygo-review").is_none());
    assert!(cfg["providers"]["zygo"]["models"].get("review").is_none());
    let c = ctx(&fx, |c| {
        c.config.roles.remove("read");
    });
    assert!(built(&c).1["agents"].get("explore").is_none());
}

/// T§17 check 14, ST4 verified (`docs/premises.md` row ST4, SX-10): each OpenCode `zygo-<role>` prompt, of a built-in
/// and of a custom role, equals the role prompt and holds no mechanics text; the system-prompt transform is the one
/// owner of that text (session text design T§7.2 item 3).
#[test]
fn st4_verified_zygo_role_prompt_is_the_role_prompt() {
    let fx = fx();
    let custom = CustomRole { model: "claude-sonnet-5-5".into(), description: "custom".into(), prompt: "C".into(), writes: true };
    let c = ctx(&fx, |c| {
        c.config.custom_roles.insert("cu".into(), custom.clone());
    });
    let (_, cfg) = built(&c);
    let mech = mechanics(&c.view);
    assert!(!mech.is_empty());
    let prompts = c.config.roles.iter().map(|(k, r)| (k, &r.prompt)).chain(c.config.custom_roles.iter().map(|(k, r)| (k, &r.prompt)));
    let mut n = 0;
    for (r, prompt) in prompts.filter(|(k, _)| **k != c.config.main_role) {
        let p = &cfg["agents"][format!("zygo-{r}")]["system"];
        assert_eq!(p, &json!(prompt), "zygo-{r}");
        assert!(!p.as_str().unwrap().contains(&mech), "zygo-{r}");
        n += 1;
    }
    assert!(n >= 2, "{n}");
    assert_eq!(cfg["agents"]["zygo-cu"]["system"], "C");
}

#[test]
fn default_agent_follows_main_role() {
    let fx = fx();
    let with = |main: &str, eff: Option<&str>| {
        let c = ctx(&fx, |c| {
            c.config.main_role = main.into();
            c.view.main_role = main.into();
            c.effective_role = eff.map(String::from);
            c.view.effective_role = eff.map(String::from);
        });
        built(&c).1
    };
    let denied = |cfg: &Value| -> Vec<String> {
        ["build", "plan", "general", "explore"].into_iter().filter(|n| cfg["agents"][*n].get("permissions").is_some()).map(String::from).collect()
    };
    // The main agent never gets the edit deny rule: the lead edits freely. A role with `writes = false` keeps it.
    let cfg = with("lead", Some("lead"));
    assert_eq!(cfg["default_agent"], "build");
    assert!(denied(&cfg).is_empty());
    let cfg = with("plan", Some("plan"));
    assert_eq!(cfg["default_agent"], "plan");
    assert!(denied(&cfg).is_empty());
    let cfg = with("code", Some("code"));
    assert!(cfg.get("default_agent").is_none());
    assert!(denied(&cfg).is_empty());
    let cfg = with("design", Some("design"));
    assert!(cfg.get("default_agent").is_none());
    assert!(denied(&cfg).is_empty());
    for eff in [Some("code"), None] {
        let cfg = with("lead", eff);
        assert_eq!(cfg["default_agent"], "build");
        assert!(denied(&cfg).is_empty(), "{eff:?}");
    }
}

#[test]
fn env_rows_and_args() {
    let fx = fx();
    let c = ctx(&fx, |c| {
        c.yolo = true;
        c.args = vec!["run".into()];
    });
    let (spec, cfg) = built(&c);
    let get = |k: &str| spec.env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    assert_eq!(get("OPENCODE_CONFIG_DIR"), None); // OC-4, V§6.1.4
    assert_eq!(spec.args, ["run", "--standalone", "--auto"]);
    assert_eq!(spec.lines, ["plugins: partial"]);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    let c = ctx(&fx, |c| c.args = vec!["run".into(), "x".into()]);
    assert_eq!(oc().build(&c).unwrap().args, ["run", "--standalone", "x"]);
}

fn yolo_args(args: &[&str]) -> ChildSpec {
    let fx = fx();
    let c = ctx(&fx, |c| {
        c.yolo = true;
        c.args = args.iter().map(|s| s.to_string()).collect();
    });
    oc().build(&c).unwrap()
}

fn skipped(spec: &ChildSpec, why: &str) {
    assert!(spec.log.contains(&format!("degraded: --yolo ({why})")), "{:?}", spec.log);
    assert!(spec.lines.iter().any(|l| l.starts_with("zygo: --yolo has no effect for opencode")), "{:?}", spec.lines);
}

#[test]
fn yolo_after_run() {
    assert_eq!(yolo_args(&["run", "x"]).args, ["run", "--standalone", "--auto", "x"]);
}

#[test]
fn yolo_tui_no_args() {
    let spec = yolo_args(&[]);
    assert_eq!(spec.args, ["--standalone", "--auto"]);
    assert!(!spec.log.iter().any(|l| l.contains("--yolo")), "{:?}", spec.log);
}

#[test]
fn yolo_user_flags_before_run() {
    // Position only: OpenCode 1.18.16 rejects any flag before a subcommand, so this layout does not run there.
    assert_eq!(yolo_args(&["--log-level", "debug", "run", "hi"]).args, ["--log-level", "debug", "run", "--standalone", "--auto", "hi"]);
}

#[test]
fn yolo_tui_with_flags_or_project() {
    assert_eq!(yolo_args(&["-c", "proj"]).args, ["--standalone", "--auto", "-c", "proj"]);
}

#[test]
fn yolo_other_subcommand_skipped() {
    // OC-7: `attach` and `plug` are not OpenCode 2 subcommands, so they are directories of a TUI launch and get
    // `--standalone` first; OC-8 (V§6.3.3): `place_auto` follows the same rule, so they get `--auto` too.
    for (name, want) in [("serve", &["serve", "x"][..]), ("models", &["models", "--standalone", "x"][..])] {
        let spec = yolo_args(&[name, "x"]);
        assert_eq!(spec.args, want);
        skipped(&spec, &format!("opencode {name} has no --auto"));
        assert!(spec.lines.contains(&format!("zygo: --yolo has no effect for opencode {name}")), "{:?}", spec.lines);
    }
    for name in ["attach", "plug"] {
        let spec = yolo_args(&[name, "x"]);
        assert_eq!(spec.args, ["--standalone", "--auto", name, "x"]);
        assert!(!spec.log.iter().any(|l| l.contains("--yolo")), "{:?}", spec.log);
    }
}

#[test]
fn yolo_first_subcommand_wins() {
    assert_eq!(yolo_args(&["run", "serve"]).args, ["run", "--standalone", "--auto", "serve"]);
}

#[test]
fn yolo_scan_stops_at_double_dash() {
    assert_eq!(yolo_args(&["run", "--", "serve"]).args, ["run", "--standalone", "--auto", "--", "serve"]);
    // OC-8 (D61 v, V§6.3.3): no subcommand before `--` is a TUI launch, so `--auto` goes first
    let spec = yolo_args(&["--", "run", "x"]);
    assert_eq!(spec.args, ["--standalone", "--auto", "--", "run", "x"]);
    assert!(!spec.log.iter().any(|l| l.contains("--yolo")), "{:?}", spec.log);
}

fn oc2_ctx_args(fx: &Fx, args: &[&str], yolo: bool) -> LaunchCtx {
    ctx(fx, |c| {
        c.yolo = yolo;
        c.args = args.iter().map(|s| s.to_string()).collect();
    })
}

/// The arguments `build` gives for `args` (V§6.1.2), with or without `--yolo`.
fn oc2_built(args: &[&str], yolo: bool) -> Vec<String> {
    let fx = fx();
    oc().build(&oc2_ctx_args(&fx, args, yolo)).unwrap().args
}

/// The refusal line for `args` (V§6.1.3).
fn oc2_refused(args: &[&str]) -> Option<String> {
    let fx = fx();
    oc().refusal(&oc2_ctx_args(&fx, args, false))
}

#[test]
fn oc2_path_tui_gets_standalone_first() {
    assert_eq!(oc2_built(&[], false), ["--standalone"]);
    assert_eq!(oc2_built(&["./proj"], false), ["--standalone", "./proj"]);
    assert_eq!(oc2_built(&["--", "run"], false), ["--standalone", "--", "run"]);
}

#[test]
fn oc2_path_command_paths_get_standalone_after_the_last_word() {
    assert_eq!(oc2_built(&["run", "x"], false), ["run", "--standalone", "x"]);
    assert_eq!(oc2_built(&["debug", "config"], false), ["debug", "config", "--standalone"]);
    assert_eq!(oc2_built(&["mcp", "list", "--print-logs"], false), ["mcp", "list", "--standalone", "--print-logs"]);
    assert_eq!(oc2_built(&["session", "list"], false), ["session", "--standalone", "list"]);
}

#[test]
fn oc2_path_other_subcommands_pass_as_typed() {
    for args in [&["upgrade"][..], &["update"], &["uninstall"], &["serve"], &["debug", "paths"], &["mcp", "add"], &["plugin"]] {
        assert_eq!(oc2_built(args, false), args, "{args:?}");
    }
}

#[test]
fn oc2_path_a_users_own_standalone_is_not_doubled() {
    for args in [&["--standalone", "run"][..], &["run", "--standalone", "x"], &["--standalone=true"]] {
        assert_eq!(oc2_built(args, false), args, "{args:?}");
    }
    assert_eq!(oc2_built(&["--", "--standalone"], false), ["--standalone", "--", "--standalone"]);
}

#[test]
fn oc2_path_yolo_order_is_standalone_then_auto() {
    assert_eq!(oc2_built(&[], true), ["--standalone", "--auto"]);
    assert_eq!(oc2_built(&["run", "x"], true), ["run", "--standalone", "--auto", "x"]);
}

#[test]
fn oc2_path_refusal_lines() {
    let server = Some("--server is not supported; zygo starts OpenCode with its own server".to_string());
    let service = |sub: &str| Some(format!("opencode {sub} manages the shared OpenCode service; run it without zygo"));
    for args in [&["--server", "http://x"][..], &["--server=http://x"], &["run", "--server=http://x"]] {
        assert_eq!(oc2_refused(args), server, "{args:?}");
    }
    assert_eq!(oc2_refused(&["serve", "--service"]), service("serve"));
    assert_eq!(oc2_refused(&["service", "status"]), service("service"));
    assert_eq!(oc2_refused(&["pair"]), service("pair"));
    // PV6 holds (2026-12-08): `acp` passes
    assert_eq!(oc2_refused(&["acp"]), None);
    assert_eq!(oc2_refused(&["--service"]), service("--service"), "no subcommand: the flag names the line");
    for args in [&["serve"][..], &["run", "--", "--server"], &["--", "--service"], &["./service"], &[]] {
        assert_eq!(oc2_refused(args), None, "{args:?}");
    }
    // the table order of V§6.1.3: the first match gives the line
    assert_eq!(oc2_refused(&["serve", "--service", "--server", "http://x"]), server);
    assert_eq!(oc2_refused(&["pair", "--server=http://x"]), server);
}

/// The arguments and the inline config that `build` gives for `args` (V§6.3.2), with or without `--yolo`.
fn oc2_cli_built(args: &[&str], yolo: bool) -> (ChildSpec, Value) {
    let fx = fx();
    built(&oc2_ctx_args(&fx, args, yolo))
}

#[test] // item 10, V§6.3.2: a TUI model pick goes into `model` and the model of the default agent
fn oc2_cli_tui_pick_model_goes_into_the_inline_config() {
    for (args, want) in [
        (&["-m", "zygo/code"][..], &["--standalone"][..]),
        (&["--model=zygo/code"], &["--standalone"]),
        (&["--model", "zygo/code", "./proj"], &["--standalone", "./proj"]),
    ] {
        let (spec, cfg) = oc2_cli_built(args, false);
        assert_eq!(spec.args, want, "{args:?}");
        assert_eq!(cfg["model"], "zygo/code", "{args:?}");
        assert_eq!(cfg["default_agent"], "build", "{args:?}");
        assert_eq!(cfg["agents"]["build"]["model"], "zygo/code", "{args:?}");
        assert_eq!(cfg["agents"]["plan"]["model"], "zygo/plan#medium", "{args:?}");
    }
}

#[test] // item 10, V§6.3.2: a TUI agent pick sets `default_agent`; the tokens after `--` stay
fn oc2_cli_tui_pick_agent_sets_default_agent() {
    let (spec, cfg) = oc2_cli_built(&["--agent", "plan"], false);
    assert_eq!(spec.args, ["--standalone"]);
    assert_eq!(cfg["default_agent"], "plan");
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["agents"]["plan"]["model"], "zygo/plan#medium");
    let (spec, cfg) = oc2_cli_built(&["--agent=plan", "-m", "zygo/code"], false);
    assert_eq!(spec.args, ["--standalone"]);
    assert_eq!(cfg["default_agent"], "plan");
    assert_eq!(cfg["model"], "zygo/code");
    assert_eq!(cfg["agents"]["plan"]["model"], "zygo/code");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/lead#medium");
    let (spec, cfg) = oc2_cli_built(&["--", "-m", "x"], false);
    assert_eq!(spec.args, ["--standalone", "--", "-m", "x"]);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["default_agent"], "build");
}

#[test] // item 10, V§6.3.2: `run` and `mini` take the pick tokens, so they stay
fn oc2_cli_run_and_mini_keep_the_pick_tokens() {
    let (spec, cfg) = oc2_cli_built(&["run", "-m", "zygo/code"], false);
    assert_eq!(spec.args, ["run", "--standalone", "-m", "zygo/code"]);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/lead#medium");
    let (spec, cfg) = oc2_cli_built(&["mini", "--agent", "plan"], false);
    assert_eq!(spec.args, ["mini", "--standalone", "--agent", "plan"]);
    assert_eq!(cfg["default_agent"], "build");
}

#[test] // item 11, V§6.3.3 (D61 v); backlog OC-7 for OC-8 (1), (2)
fn oc2_cli_yolo_places_auto_for_the_tui_and_run_only() {
    assert_eq!(oc2_built(&[], true), ["--standalone", "--auto"]);
    assert_eq!(oc2_built(&["run", "x"], true), ["run", "--standalone", "--auto", "x"]);
    assert_eq!(oc2_built(&["-c", "run", "x"], true), ["-c", "run", "--standalone", "--auto", "x"]);
    assert_eq!(oc2_built(&["./attach"], true), ["--standalone", "--auto", "./attach"]);
    assert_eq!(oc2_built(&["attach", "x"], true), ["--standalone", "--auto", "attach", "x"]);
    // D61 (v): `--auto` first for the TUI also when the arguments hold `--`
    let (spec, _) = oc2_cli_built(&["--", "run", "x"], true);
    assert_eq!(spec.args, ["--standalone", "--auto", "--", "run", "x"]);
    assert!(!spec.log.iter().any(|l| l.contains("--yolo")), "{:?}", spec.log);
    assert!(spec.lines.iter().all(|l| !l.contains("--yolo")), "{:?}", spec.lines);
    for (args, name, want) in [
        (&["mini"][..], "mini", &["mini", "--standalone"][..]),
        (&["update"], "update", &["update"]),
        (&["--auto", "pair"], "pair", &["--auto", "pair"]),
    ] {
        let (spec, _) = oc2_cli_built(args, true);
        assert_eq!(spec.args, want, "{args:?}");
        assert!(spec.lines.contains(&format!("zygo: --yolo has no effect for opencode {name}")), "{:?}", spec.lines);
        assert!(spec.log.contains(&format!("degraded: --yolo (opencode {name} has no --auto)")), "{:?}", spec.log);
    }
}

#[test] // V§6.3.3: the subcommands of SUBCOMMANDS without `run`, in its order
fn oc2_cli_no_auto_is_the_subcommands_without_run() {
    use zygo_launch::client::opencode::NO_AUTO;
    let want: Vec<&str> = zygo_core::client::opencode::SUBCOMMANDS.iter().copied().filter(|s| *s != "run").collect();
    assert_eq!(NO_AUTO.len(), 18);
    assert_eq!(NO_AUTO.as_slice(), want.as_slice());
}

#[test] // backlog OC-7 for OC-8 (3); D61 (t): a root or command boolean before the subcommand does not bypass the refusal
fn oc2_cli_a_root_boolean_does_not_bypass_the_refusal() {
    let service = |sub: &str| Some(format!("opencode {sub} manages the shared OpenCode service; run it without zygo"));
    for (args, sub) in [
        (&["--standalone", "service", "start"][..], "service"),
        (&["--auto", "pair"], "pair"),
        (&["-c", "service"], "service"),
        (&["--continue", "machine"], "machine"),
        (&["--fork", "service"], "service"),
        (&["--thinking", "pair"], "pair"),
    ] {
        assert_eq!(oc2_refused(args), service(sub), "{args:?}");
    }
}

#[test] // OC-12 (oc-parse P7; V§6.1.3): an unknown flag or a flag that is not a root value flag does not hide the subcommand
fn oc12_a_flag_without_a_root_value_does_not_bypass_the_refusal() {
    let service = |sub: &str| Some(format!("opencode {sub} manages the shared OpenCode service; run it without zygo"));
    for (args, sub) in [
        (&["--pure", "service", "start"][..], "service"),
        (&["-x", "pair"], "pair"),
        (&["--format", "service", "start"], "service"),
        (&["-m", "service", "--help"], "service"),
        // a boolean takes `true` (oc-parse P8, `--print-logs true pair`)
        (&["--print-logs", "true", "pair"], "pair"),
    ] {
        assert_eq!(oc2_refused(args), service(sub), "{args:?}");
    }
    // a root value flag takes the word (D99 R2); a model id is not a subcommand name
    // an unknown flag and `-m`/`--model` take no word: the word is the directory of a TUI launch (oc-parse P8)
    for args in [
        &["--session", "service"][..],
        &["--prompt", "pair"],
        &["-m", "zygo/code"],
        &["--pure"],
        &["--pure", "X", "service"],
        &["--model", "zygo/lead", "service"],
        &["--pure", "true", "pair"],
        // PV6 holds (2026-12-08): `acp` passes
        &["--agent", "acp"],
    ] {
        assert_eq!(oc2_refused(args), None, "{args:?}");
    }
}

#[test] // OC-12 (oc-parse P7): `run` after an unknown or non-root flag is the subcommand, so it gets the places of `run`
fn oc12_run_after_an_unknown_flag_gets_the_run_places() {
    assert_eq!(oc2_built(&["--pure", "run", "x"], true), ["--pure", "run", "--standalone", "--auto", "x"]);
    let (spec, cfg) = oc2_cli_built(&["-m", "run", "x"], false);
    assert_eq!(spec.args, ["-m", "run", "--standalone", "x"]);
    assert_eq!(cfg["model"], "zygo/lead#medium", "no TUI pick");
}

#[test]
fn build_fails_without_a_zygo_path() {
    let fx = fx();
    assert!(OpenCode { zygo: PathBuf::new() }.build(&ctx(&fx, |_| {})).is_err());
}

#[cfg(unix)]
#[test]
fn non_utf8_session_dir_is_refused_not_rewritten() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let fx = fx();
    let mut c = ctx(&fx, |_| {});
    let root = fx.root.join(OsStr::from_bytes(b"s\xff"));
    c.session_dir = SessionDir::new(root.clone());
    let e = OpenCode { zygo: PathBuf::from("/opt/zygo") }.build(&c).err().unwrap();
    assert_eq!(e.to_string(), "cannot use the session directory path: it is not valid UTF-8");
    assert!(!root.exists(), "build wrote nothing before the refusal");
}

fn has(v: &Value, path: &str) -> bool {
    let Some((head, rest)) = path.split_once('.').map(|(h, r)| (h, Some(r))).or(Some((path, None))) else { return false };
    let next = |c: &Value| rest.is_none_or(|r| has(c, r));
    match v.as_object() {
        Some(o) if head == "<k>" => o.values().any(next),
        Some(o) => o.get(head).is_some_and(next),
        None => false,
    }
}

#[test]
fn inline_config_validates_against_the_pinned_schema() {
    let fx = fx();
    assert_valid(&built(&ctx(&fx, |_| {})).1);
    let c = ctx(&fx, |c| {
        c.config
            .custom_roles
            .insert("ro".into(), CustomRole { model: "claude-sonnet-5-5".into(), description: "d".into(), prompt: "p".into(), writes: false });
    });
    assert_valid(&built(&c).1);
    let c = ctx(&fx, |c| lead_model(c).facts.as_mut().unwrap().max_output_tokens = 0);
    assert_valid(&built(&c).1);
    assert_valid(&built(&with_plugins(&fx, vec![acme(&fx)], &[], &[])).1);
}

// ---- OC-2: the native inline config and the edit deny rule (V§6.2.1, V§6.2.2; V§13 items 1 and 2) ----

/// The edit deny rule of V§6.2.2: one `permissions` rule set.
fn deny() -> Value {
    json!([{"action": "edit", "resource": "*", "effect": "deny"}])
}

fn ro_role() -> CustomRole {
    CustomRole { model: "claude-sonnet-5-5".into(), description: "read only".into(), prompt: "P".into(), writes: false }
}

fn rw_role() -> CustomRole {
    CustomRole { model: "claude-sonnet-5-5".into(), description: "writer".into(), prompt: "Q".into(), writes: true }
}

/// The keys of the object `v`.
fn keyset(v: &Value) -> BTreeSet<String> {
    v.as_object().expect("an object").keys().cloned().collect()
}

/// Each role of the launch with its description, prompt and `writes`.
fn all_roles(c: &LaunchCtx) -> Vec<(String, String, String, bool)> {
    c.config
        .roles
        .iter()
        .map(|(k, r)| (k.clone(), r.description.clone(), r.prompt.clone(), r.writes))
        .chain(c.config.custom_roles.iter().map(|(k, r)| (k.clone(), r.description.clone(), r.prompt.clone(), r.writes)))
        .collect()
}

#[test]
fn oc2_config_each_native_key_has_its_value() {
    let fx = fx();
    let mut c = with_plugins(&fx, vec![acme(&fx)], &[], &[]);
    c.config.custom_roles.insert("ro".into(), ro_role());
    let (_, cfg) = built(&c);
    assert_eq!(cfg["$schema"], "https://opencode.ai/config.json");
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["default_agent"], "build");
    let p = &cfg["providers"]["zygo"];
    assert_eq!(keyset(p), keyset(&json!({"headers": 0, "models": 0, "name": 0, "package": 0, "settings": 0})));
    assert_eq!(p["package"], "aisdk:@ai-sdk/anthropic");
    assert_eq!(p["name"], "zygo");
    assert_eq!(keyset(&p["settings"]), keyset(&json!({"apiKey": 0, "baseURL": 0})));
    assert_eq!(p["settings"]["baseURL"], "http://127.0.0.1:4/anthropic/v1");
    assert_token_key(&p["settings"]["apiKey"], &fx);
    assert_eq!(p["headers"], json!({"X-Zygo-Session": "S1", "X-Zygo-Agent-Version": "1.18.16"}));
    let roles = all_roles(&c);
    let models = p["models"].as_object().unwrap();
    assert_eq!(models.keys().collect::<BTreeSet<_>>(), roles.iter().map(|r| &r.0).collect::<BTreeSet<_>>());
    for (k, m) in models {
        assert_eq!(m["name"], json!(k), "{k}");
        assert_eq!(keyset(m), keyset(&json!({"limit": 0, "name": 0})), "{k}");
        assert_eq!(keyset(&m["limit"]), keyset(&json!({"context": 0, "output": 0})), "{k}");
    }
    assert_eq!(
        cfg["policies"],
        json!([{"action": "provider.use", "resource": "*", "effect": "deny"}, {"action": "provider.use", "resource": "zygo", "effect": "allow"}])
    );
    let a = &cfg["agents"];
    // The lead edits freely: the main agent has no edit deny rule.
    assert_eq!(a["build"], json!({"model": "zygo/lead#medium"}));
    for (name, role) in [("plan", "plan"), ("general", "code"), ("explore", "read")] {
        assert_eq!(a[name], json!({"model": format!("zygo/{role}#medium")}), "{name}");
    }
    assert_eq!(a["title"], json!({"model": "zygo/read#medium"}));
    for (r, description, prompt, writes) in roles.iter().filter(|r| r.0 != c.config.main_role) {
        let model = if zygo_core::role_effort::is_builtin_role(r) {
            format!("zygo/{r}#{}", zygo_core::RoleEffort::default_for(r).as_str())
        } else {
            format!("zygo/{r}")
        };
        let mut want = json!({"mode": "subagent", "description": description, "system": prompt, "model": model});
        if !writes {
            want["permissions"] = deny();
        }
        assert_eq!(a[format!("zygo-{r}")], want, "zygo-{r}");
    }
    assert_eq!(a["zygo-ro"]["permissions"], deny());
    assert_eq!(a["acme-helper"], json!({"mode": "subagent", "description": "say \"hi\"", "system": "You help.\n"}));
    let servers = &cfg["mcp"]["servers"];
    assert_eq!(
        servers["zygo"],
        json!({"type": "local", "command": ["/opt/zy go/zygo", "mcp", "--agent", "opencode"], "codemode": false, "protocol": "legacy"})
    );
    let r = zygo_core::paths::plain(&c.session_dir.root.join("opencode/plugin-root/acme")).to_string_lossy().into_owned();
    assert_eq!(
        servers["acme-srv"],
        json!({"type": "local", "command": [format!("{r}/bin/srv"), "--root", &r], "environment": {"K": format!("{r}/d")}, "codemode": false})
    );
    assert_eq!(cfg["commands"]["acme-ship"], json!({"description": "Ship it", "template": "Ship $ARGUMENTS\n"}));
}

#[test]
fn oc2_config_key_paths_match_the_native_fixture() {
    let fx = fx();
    let mut c = with_plugins(&fx, vec![acme(&fx)], &[], &[]);
    c.config.custom_roles.insert("ro".into(), ro_role());
    let (_, cfg) = built(&c);
    let fix = fixture("inline-config-native.json");
    for p in [
        "$schema",
        "model",
        "providers.zygo.package",
        "providers.zygo.name",
        "providers.zygo.settings.baseURL",
        "providers.zygo.settings.apiKey",
        "providers.zygo.headers",
        "providers.zygo.models.<k>.name",
        "providers.zygo.models.<k>.limit.context",
        "providers.zygo.models.<k>.limit.output",
        "policies",
        "agents.build.model",
        "agents.title.model",
        "agents.<k>.mode",
        "agents.<k>.description",
        "agents.<k>.system",
        "agents.<k>.model",
        "agents.<k>.permissions",
        "commands.<k>.template",
        "commands.<k>.description",
        "mcp.servers.zygo.type",
        "mcp.servers.zygo.command",
        "mcp.servers.zygo.codemode",
        "mcp.servers.zygo.protocol",
    ] {
        assert!(has(&fix, p), "fixture lacks {p}");
        assert!(has(&cfg, p), "config lacks {p}");
    }
    for p in ["/providers/zygo/package", "/providers/zygo/name", "/policies", "/mcp/servers/zygo/codemode", "/mcp/servers/zygo/protocol"] {
        assert_eq!(cfg.pointer(p), fix.pointer(p), "{p}");
    }
    assert_eq!(cfg["agents"]["zygo-ro"]["permissions"], fix["agents"]["zygo-code"]["permissions"]);
}

#[test]
fn oc2_config_has_none_of_the_eight_v1_keys() {
    let fx = fx();
    let cases: Vec<(&str, LaunchCtx)> = vec![
        ("default", ctx(&fx, |_| {})),
        ("acme", with_plugins(&fx, vec![acme(&fx)], &[], &[])),
        ("ro", ctx(&fx, |c| drop(c.config.custom_roles.insert("ro".into(), ro_role())))),
        ("no read", ctx(&fx, |c| drop(c.config.roles.remove("read")))),
    ];
    for (what, c) in cases {
        let (_, cfg) = built(&c);
        for k in ["provider", "agent", "command", "permission", "plugin", "small_model", "enabled_providers", "disabled_providers"] {
            assert!(cfg.get(k).is_none(), "{what}: {k}");
        }
        for (n, a) in cfg["agents"].as_object().unwrap() {
            assert!(a.get("permission").is_none() && a.get("prompt").is_none(), "{what}: {n}");
        }
        let p = &cfg["providers"]["zygo"];
        assert!(p.get("npm").is_none() && p.get("options").is_none(), "{what}");
        assert_eq!(cfg["mcp"].as_object().unwrap().keys().collect::<Vec<_>>(), ["servers"], "{what}");
    }
}

#[test]
fn oc2_config_title_follows_read() {
    let fx = fx();
    assert_eq!(built(&ctx(&fx, |_| {})).1["agents"]["title"], json!({"model": "zygo/read#medium"}));
    let c = ctx(&fx, |c| drop(c.config.roles.remove("read")));
    assert_eq!(built(&c).1["agents"]["title"]["model"], "zygo/lead#medium");
    let c = ctx(&fx, |c| {
        c.config.roles.remove("read");
        c.config.main_role = "plan".into();
        c.view.main_role = "plan".into();
    });
    assert_eq!(built(&c).1["agents"]["title"]["model"], "zygo/plan#medium");
}

#[test]
fn oc2_config_user_disables_are_not_copied() {
    let fx = fx();
    let c = pf_ctx(&fx, &[("OPENCODE_CONFIG", fx.root.join("custom/oc.json"))], |_| {});
    let (_, plain) = built(&c);
    put(&fx, "home/.config/opencode/opencode.jsonc", "// c\n{\"disabled_providers\":[\"a\",\"zygo\",],}");
    put(&fx, "home/.config/opencode/config", "disabled_providers = [\"legacy\", \"a\"]\n");
    put(&fx, "custom/oc.json", r#"{"disabled_providers":["b","a"]}"#);
    put(&fx, "repo/opencode.json", r#"{ not json "disabled_providers":["bad"]"#);
    std::fs::create_dir_all(fx.root.join("repo/.opencode/opencode.jsonc")).unwrap(); // unreadable: a directory
    put(&fx, "repo/sub/opencode.jsonc", r#"{"disabled_providers":["c"]}"#);
    put(&fx, "home/.opencode/opencode.json", r#"{"disabled_providers":["d","c"]}"#);
    assert_eq!(oc().preflight(&c), Err(Preflight { file: fx.root.join("home/.config/opencode/opencode.jsonc"), key: "disabled_providers".into() }));
    let (_, cfg) = built(&c);
    assert_eq!(cfg, plain);
}

#[test]
fn oc2_config_mcp_entries_have_codemode_off() {
    let fx = fx();
    let (_, cfg) = built(&with_plugins(&fx, vec![acme(&fx)], &[], &[]));
    let servers = cfg["mcp"]["servers"].as_object().unwrap();
    assert_eq!(keyset(&cfg["mcp"]["servers"]), keyset(&json!({"acme-srv": 0, "zygo": 0})));
    for (k, s) in servers {
        assert_eq!(s["codemode"], json!(false), "{k}");
        assert_eq!(s.get("protocol").is_some(), k == "zygo", "{k}");
    }
}

#[test]
fn oc2_config_main_agent_has_no_permissions() {
    let fx = fx();
    let (_, cfg) = built(&ctx(&fx, |_| {}));
    assert_eq!(cfg["agents"]["build"], json!({"model": "zygo/lead#medium"}));
    let c = ctx(&fx, |c| {
        c.config.main_role = "plan".into();
        c.view.main_role = "plan".into();
        c.view.effective_role = Some("plan".into());
        c.effective_role = Some("plan".into());
    });
    let (_, cfg) = built(&c);
    assert_eq!(cfg["agents"]["plan"], json!({"model": "zygo/plan#medium"}));
    assert_eq!(cfg["default_agent"], "plan");
}

#[test]
fn oc2_config_a_role_without_writes_has_the_deny_rule() {
    let fx = fx();
    let c = ctx(&fx, |c| {
        c.config.custom_roles.insert("ro".into(), ro_role());
        c.config.custom_roles.insert("rw".into(), rw_role());
    });
    let (_, cfg) = built(&c);
    let a = &cfg["agents"];
    assert_eq!(a["zygo-ro"]["permissions"], deny());
    assert!(a["zygo-rw"].get("permissions").is_none());
    let mut n = 0;
    for (r, _, _, writes) in all_roles(&c).into_iter().filter(|r| r.0 != c.config.main_role) {
        assert_eq!(a[format!("zygo-{r}")].get("permissions"), (!writes).then(deny).as_ref(), "zygo-{r}");
        n += usize::from(!writes);
    }
    assert!(n >= 2, "{n}");
}

#[test]
fn oc2_config_main_agent_has_no_deny_rule_whatever_the_session() {
    let fx = fx();
    let c = ctx(&fx, |_| {});
    let (_, cfg) = built(&c);
    assert!(cfg["agents"]["build"].get("permissions").is_none());
    for eff in [Some("code"), None] {
        let c = ctx(&fx, |c| {
            c.effective_role = eff.map(String::from);
            c.view.effective_role = eff.map(String::from);
        });
        let (_, cfg) = built(&c);
        for n in ["build", "plan", "general", "explore"] {
            assert!(cfg["agents"][n].get("permissions").is_none(), "{eff:?}: {n}");
        }
    }
}

#[test]
fn oc2_preflight_does_not_read_the_main_agent_edit_permission() {
    let fx = fx();
    put(&fx, "repo/opencode.json", r#"{"agent":{"build":{"permission":{"edit":"allow"}}}}"#);
    let c = pf_ctx(&fx, &[], |_| {});
    assert_eq!(oc().preflight(&c), Ok(()));
}

// ---- Task 3: the plugin file ----

const TEMPLATE: &str = include_str!("../src/client/opencode/opencode-plugin.js");

fn plugin_js(c: &LaunchCtx, zygo: &Path) -> String {
    OpenCode { zygo: zygo.to_path_buf() }.build(c).unwrap();
    std::fs::read_to_string(c.session_dir.root.join("opencode/plugins/zygo/index.js")).unwrap()
}

/// The V2 plugin text against the OpenCode 2 fixtures (`fixtures/opencode/plugin-hooks.json`): each hook point that
/// the plugin registers was seen by the probe with the keys the plugin reads (OC-5, V§6.4.1, V§6.4.2).
#[test]
fn plugin_text_matches_the_fixtures() {
    assert_eq!(TEMPLATE.matches("__ZYGO_PATH__").count(), 1);
    assert!(TEMPLATE.contains("export default Plugin.define({"));
    let hooks = fixture("plugin-hooks.json");
    for (key, point) in [
        ("tool.execute.before", "ctx.tool.hook(\"execute.before\""),
        ("tool.execute.after", "ctx.tool.hook(\"execute.after\""),
        ("session.context", "ctx.session.hook(\"context\""),
        ("session.compaction", "ctx.session.hook(\"compaction\""),
        ("session.prompt", "ctx.session.hook(\"prompt\""),
    ] {
        assert!(hooks.get(key).is_some(), "{key}");
        assert!(TEMPLATE.contains(point), "{point}");
    }
    let before = &hooks["tool.execute.before"]["first"]["event"];
    for k in ["tool", "sessionID", "id", "agent", "input"] {
        assert!(before.get(k).is_some(), "execute.before {k}");
    }
    let after = &hooks["tool.execute.after"]["first"]["event"];
    assert_eq!(after["tool"], "shell");
    assert!(after["status"].is_string());
    assert!(after["result"]["output"]["output"].is_string());
    assert!(after["result"]["content"].is_array());
    let context = &hooks["session.context"]["first"];
    assert!(context["sessionID"].is_string() && context["model"]["providerID"].is_string() && context["model"]["id"].is_string());
    assert!(hooks["setup.start"]["first"]["location"]["directory"].is_string());
    for t in [
        "ctx.location",
        "\"--agent\", \"opencode\"",
        "const CALL_MS = 10000;",
        "permissionDecision",
        "updatedToolOutput",
        "event.result = {",
        "event.system.push({ type: \"text\", text })",
        "ZYGO_MAIN_ROLE",
        "event.model",
        "stdin.on(\"error\"",
        "\"guard\"",
        "\"trim\"",
        "\"work\"",
        "\"session-start\"",
        "\"pre-compact\"",
        "\"subagent\"",
        "\"session.created\"",
        "parentID",
        "performance.now()",
        "description: \"zygo mail\"",
    ] {
        assert!(TEMPLATE.contains(t), "{t}");
    }
    // The K2 and K3 windows read the monotonic clock (review L3), which the driver's fake clock replaces.
    assert!(!TEMPLATE.contains("Date.now"));
}

#[test]
fn generated_plugin_embeds_the_json_escaped_path() {
    let fx = fx();
    let path = r#"/tmp/a b/"q"\z"#;
    let js = plugin_js(&ctx(&fx, |_| {}), Path::new(path));
    assert!(js.contains(&format!("const ZYGO = {};", serde_json::to_string(path).unwrap())));
    assert!(!js.contains("__ZYGO_PATH__"));
    assert!(!js.contains("spawn(\""));
}

// ---- OC-5: the V2 plugin under node (V§6.4.1 to V§6.4.3, V§6.4.5 to V§6.4.7; V§13 items 13 to 16a) ----

/// What one run of the V2 driver under node saw: the driver's `res` object, the lines of `calls.txt` (one
/// `zygo` argument list per call) and the run folder (`stdin-<hook>.json` and `.jsonl`).
#[cfg(unix)]
struct NodeRun {
    result: Value,
    calls: String,
    dir: PathBuf,
}

#[cfg(unix)]
impl NodeRun {
    fn calls(&self) -> Vec<&str> {
        self.calls.lines().collect()
    }

    /// The stdin of each `zygo hook <name>` call, in call order.
    fn stdins(&self, name: &str) -> Vec<Value> {
        let text = std::fs::read_to_string(self.dir.join(format!("stdin-{name}.jsonl"))).unwrap_or_default();
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    /// The `--event` value of each `zygo hook workspace` call, in call order. The plugin's one chain (`ws`) starts
    /// each call after the one before it ended, so this order is the plugin's decision order (D51 a, s).
    fn ws_calls(&self) -> Vec<&str> {
        self.calls().into_iter().filter_map(|l| l.strip_prefix("hook workspace --agent opencode --event ")).collect()
    }

    /// The stdin of each `zygo hook workspace` call, in call order.
    fn ws_payloads(&self) -> Vec<Value> {
        self.stdins("workspace")
    }
}

/// The recording stub `zygo` of [v2_run]: it appends its stdin to `$V2_OUT/stdin-<hook>.json(l)`, then its arguments
/// to `$V2_OUT/calls.txt` (so a call that `calls()` shows has its stdin recorded), and answers by `STUB_MODE`: `fail` exits 1; `gdeny` denies `guard` with `G`; `ok` gives the `trim` view `VIEW`, the `session-start` text `TEXT` plus its
/// `--event` value, and the `pre-compact` text `KEEP`; `hang` does not return (the plugin's call timer ends it); each
/// other case gives no output. A `workspace` call (`$6` is its `--event` value) answers by its own modes (OC-6):
/// `wshang` does not return, `wsfail` exits 1, `mail` gives the mail line for `message`, `agentdeny` denies `pre-tool`
/// with `WS`; each other `workspace` call gives no output. `trimhang`: only `trim` does not return. A call that does
/// not return records its process id in `$V2_OUT/pids.txt`, and returns at once when `$V2_OUT/nohang` exists (the
/// driver's `release()`).
#[cfg(unix)]
const V2_STUB: &str = r##"#!/bin/sh
d="$V2_OUT"
cat > "$d/stdin-$2.json"
{ cat "$d/stdin-$2.json"; echo; } >> "$d/stdin-$2.jsonl"
echo "$*" >> "$d/calls.txt"
if [ "$STUB_MODE" = fail ]; then exit 1; fi
hang() { [ -e "$d/nohang" ] || { echo $$ >> "$d/pids.txt"; exec sleep 60; }; }
if [ "$STUB_MODE" = hang ]; then hang; exit 0; fi
if [ "$2" = workspace ]; then
  case "$6:$STUB_MODE" in
    *:wshang) hang ;;
    *:wsfail) exit 1 ;;
    message:mail) printf '%s\n' 'zygo: 2 new messages; read them with mail_read' ;;
    pre-tool:agentdeny) printf '%s' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"WS"}}' ;;
  esac
  exit 0
fi
case "$2:$STUB_MODE" in
  guard:gdeny) printf '%s' '{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"G"}}' ;;
  trim:ok) printf '%s' '{"hookSpecificOutput":{"hookEventName":"PostToolUse","updatedToolOutput":{"stdout":"VIEW"}}}' ;;
  trim:trimhang) hang ;;
  session-start:ok) printf 'TEXT%s' "$6" ;;
  pre-compact:ok) printf KEEP ;;
esac
"##;

/// The driver: a stub `@opencode/plugin` package resolves the plugin's import (D49 a), and a stub `ctx` records each
/// hook and each `ctx.session.synthetic` call and feeds `ctx.event.subscribe()` from the script. The script runs after
/// `setup` returned, with these helpers: `before(e)` (the thrown reason or `null`), `after(e)` (the event),
/// `context(e)` and `compaction(e)` (the pushed `system` list), `prompt(e)` (the event), `emit(type, data)`, `advance(ms)`, `until(f)`, `calls()`,
/// `fixture(key)` (the `first.event` of `fixtures/opencode/plugin-hooks.json`), `tool(name, sessionID, id, input)`,
/// `ended(e, status, result)` and `probe(sessionID)` (`"child"` when a `zygo_plan_status` call of the session runs
/// `work --event status` (step 4), else `"top"`). The script writes its findings to `res`. The driver does not call the
/// plugin's stop function: a stop ends the member calls that are still queued (V-C5), so only a script that tests the
/// stop calls `stop()`; node exits when the last stub call ended.
///
/// The clock is fake: `performance.now()`, `setTimeout` and `clearTimeout` are the driver's, and only `advance(ms)`
/// moves the time and runs the timers that are due. So the K2 and K3 windows (`KIND_MS`), the call timer (`CALL_MS`)
/// and the member hold (`HOLD_MS`) end only when a test says so; no test depends on real time. Only two waits read the
/// real clock, each bounded by 5 s so that a test whose condition never comes fails fast: `until(f)`, which then
/// calls `release()` and throws; and the wait for `setup` (`setup.waited` is `true` when `setup` did not return in
/// 5 s, after which `release()` lets it end). `release()` makes each later stub call return at once and kills each
/// stub call that does not return, so node exits without waiting for `sleep 60`.
#[cfg(unix)]
const V2_DRIVER: &str = r##"import { readFileSync, existsSync, writeFileSync } from "node:fs";
import plugin from "./plugin/index.js";
let clock = 1000;
const timers = new Map();
let timerIds = 0;
Object.defineProperty(globalThis, "performance", { value: { now: () => clock }, configurable: true, writable: true });
globalThis.setTimeout = (fn, ms = 0, ...args) => {
  const id = ++timerIds;
  timers.set(id, { at: clock + ms, fn, args });
  return id;
};
globalThis.clearTimeout = (id) => {
  timers.delete(id);
};
const res = {};
const synthetic = [];
const queue = [];
let wake = () => {};
const tick = () => new Promise((r) => setImmediate(r));
const hooks = {};
const reg = (k) => async (name, fn) => {
  (hooks[k + name] ??= []).push(fn);
};
const ctx = {
  location: { directory: "/r", project: { id: "p", directory: "/r" } },
  tool: { hook: reg("tool.") },
  session: { hook: reg("session."), synthetic: async (input) => (synthetic.push(input), { id: "msg-s" }) },
  event: {
    subscribe: async function* ({ signal } = {}) {
      while (!(signal && signal.aborted)) {
        if (queue.length > 0) {
          yield queue.shift();
          continue;
        }
        await new Promise((r) => (wake = r));
      }
    },
  },
};
const fire = async (name, e) => {
  for (const fn of hooks[name] ?? []) await fn(e);
};
const before = async (e) => {
  try {
    await fire("tool.execute.before", e);
    return null;
  } catch (err) {
    return err instanceof Error ? err.message : String(err);
  }
};
const after = async (e) => (await fire("tool.execute.after", e), e);
const context = async (e) => ((e.system ??= []), await fire("session.context", e), e.system);
const compaction = async (e) => ((e.system ??= []), await fire("session.compaction", e), e.system);
const prompt = async (e) => (await fire("session.prompt", e), e);
let emitted = 0;
const emit = async (type, data) => {
  queue.push({ id: "evt-" + ++emitted, created: 0, type, location: { directory: "/r" }, data });
  wake();
  for (let i = 0; i < 4; i++) await tick();
};
const advance = async (ms) => {
  clock += ms;
  for (const [id, t] of [...timers].sort((a, b) => a[1].at - b[1].at)) {
    if (t.at <= clock && timers.delete(id)) t.fn(...t.args);
  }
  for (let i = 0; i < 4; i++) await tick();
};
const release = async () => {
  writeFileSync("nohang", "");
  const killed = new Set();
  const end = Date.now() + 500;
  while (Date.now() < end) {
    for (const pid of existsSync("pids.txt") ? readFileSync("pids.txt", "utf8").split("\n") : []) {
      if (pid === "" || killed.has(pid)) continue;
      killed.add(pid);
      try {
        process.kill(Number(pid));
      } catch {}
    }
    await tick();
  }
};
const until = async (f) => {
  const end = Date.now() + 5000;
  while (!f()) {
    if (Date.now() > end) {
      await release();
      throw new Error("until: no change in 5 s");
    }
    await tick();
  }
};
const calls = () => (existsSync("calls.txt") ? readFileSync("calls.txt", "utf8") : "");
const HOOKS = JSON.parse(readFileSync(process.env.V2_HOOKS, "utf8"));
const fixture = (key) => JSON.parse(JSON.stringify(HOOKS[key].first.event));
const tool = (name, sessionID, id, input = {}) => ({ tool: name, sessionID, id, agent: "build", messageID: "msg-1", input });
const ended = (e, status = "completed", result = { content: [] }) => ({ ...e, status, result });
let probes = 0;
const probe = async (sessionID) => {
  const n = (calls().match(/^hook work .*--event status/gm) || []).length;
  await before(tool("zygo_plan_status", sessionID, "probe-" + ++probes, { text: "x" }));
  return (calls().match(/^hook work .*--event status/gm) || []).length > n ? "child" : "top";
};
let waited = false;
const stop = await (async () => {
  let done = false;
  const p = plugin.setup(ctx).finally(() => (done = true));
  const end = Date.now() + 5000;
  while (!done && Date.now() <= end) await tick();
  if (!done) {
    waited = true;
    await release();
  }
  return p;
})();
const setup = { id: plugin.id, stop: typeof stop, calls: calls(), hooks: Object.keys(hooks).sort(), waited };
try {
  await (async () => {
@@SCRIPT@@
  })();
} catch (err) {
  res.scriptThrew = String((err && err.stack) || err);
}
wake();
console.log(JSON.stringify({ ...res, setup, synthetic }));
"##;

/// [v2_run_with] with the recording stub `zygo` ([V2_STUB]); `STUB_MODE=missing` names a `zygo` that does not exist.
#[cfg(unix)]
fn v2_run(fx: &Fx, script: &str, env: &[(&str, &str)]) -> NodeRun {
    use std::os::unix::fs::PermissionsExt;
    let stub = fx.root.join("zygo-stub");
    if !stub.exists() {
        std::fs::write(&stub, V2_STUB).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let missing = env.iter().any(|(k, v)| *k == "STUB_MODE" && *v == "missing");
    v2_run_with(fx, &if missing { fx.root.join("no-such-zygo") } else { stub }, script, env)
}

/// Runs the generated plugin with `zygo` as its `zygo` path under node with [V2_DRIVER] and `script`, in a new folder of
/// `fx`, with `env` added (`ZYGO_WORKSPACE` and `ZYGO_MAIN_ROLE` are unset unless `env` sets them; `STUB_MODE` is `ok`
/// unless `env` sets it). The plugin text is written as generated; the driver's fake clock ([V2_DRIVER]) runs its
/// timers. [FAIL_SAFE] bounds the run. A node that does not start, or that exits with an error, fails the test: no skip.
#[cfg(unix)]
fn v2_run_with(fx: &Fx, zygo: &Path, script: &str, env: &[(&str, &str)]) -> NodeRun {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = fx.root.join(format!("v2-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let pkg = dir.join("node_modules/@opencode/plugin");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::create_dir_all(dir.join("plugin")).unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(pkg.join("package.json"), r#"{"name":"@opencode/plugin","type":"module","main":"index.js"}"#).unwrap();
    std::fs::write(pkg.join("index.js"), "export const Plugin = { define: (d) => d };\n").unwrap();
    std::fs::write(dir.join("plugin/index.js"), plugin_js(&ctx(fx, |_| {}), zygo)).unwrap();
    std::fs::write(dir.join("driver.mjs"), V2_DRIVER.replace("@@SCRIPT@@", script)).unwrap();
    let hooks = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/plugin-hooks.json");
    let mut cmd = std::process::Command::new("node");
    cmd.arg("driver.mjs")
        .current_dir(&dir)
        .env_remove("ZYGO_WORKSPACE")
        .env_remove("ZYGO_MAIN_ROLE")
        .env("STUB_MODE", "ok")
        .env("V2_OUT", &dir)
        .env("V2_HOOKS", hooks);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = output_within(cmd, FAIL_SAFE);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "node: {stderr}");
    let result: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("driver output: {e}; {stderr}"));
    assert!(result.get("scriptThrew").is_none(), "{}", result["scriptThrew"]);
    NodeRun { result, calls: std::fs::read_to_string(dir.join("calls.txt")).unwrap_or_default(), dir }
}

#[cfg(unix)]
const GUARD: &str = "hook guard --agent opencode";
#[cfg(unix)]
const MAIN_CALL: &str = "hook session-start --agent opencode";
#[cfg(unix)]
const SUB_CALL: &str = "hook session-start --agent opencode --event subagent";
#[cfg(unix)]
const LEAD: (&str, &str) = ("ZYGO_MAIN_ROLE", "lead");

/// V§6.4.1, V§6.4.2: one V2 definition; the wiring table binds each `zygo hook` name to its one hook point.
#[test]
fn oc2_plugin_is_one_v2_definition() {
    let t = TEMPLATE;
    assert_eq!(t.matches("import { Plugin } from \"@opencode/plugin\";").count(), 1);
    assert_eq!(t.matches("export default Plugin.define({").count(), 1);
    assert_eq!(t.matches("export ").count(), 1);
    assert!(t.contains("id: \"zygo\""));
    assert!(t.contains("async setup(ctx)"));
    assert_eq!(t.matches("__ZYGO_PATH__").count(), 1);
    assert!(!t.contains("ZygoPlugin"));
    // Each hook point once, in this order; each `run` name in the section of its hook point, in this order.
    let points = [
        ("ctx.tool.hook(\"execute.before\"", &["work", "guard"][..]),
        ("ctx.tool.hook(\"execute.after\"", &["trim", "work"][..]),
        ("ctx.session.hook(\"context\"", &["session-start"][..]),
        ("ctx.session.hook(\"compaction\"", &["pre-compact"][..]),
        ("ctx.session.hook(\"prompt\"", &[][..]),
    ];
    assert_eq!(t.matches(".hook(\"").count(), points.len());
    assert!(!t.contains("\"title\""));
    let at: Vec<usize> = points.iter().map(|(p, _)| t.find(p).unwrap_or_else(|| panic!("{p}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
    let mut names = 0;
    for (i, (p, runs)) in points.iter().enumerate() {
        let end = at.get(i + 1).copied().unwrap_or(t.len());
        let section = &t[at[i]..end];
        let found: Vec<usize> = runs.iter().map(|r| section.find(&format!("run(\"{r}\"")).unwrap_or_else(|| panic!("{p}: {r}"))).collect();
        assert!(found.windows(2).all(|w| w[0] < w[1]), "{p}: order {runs:?}");
        names += runs.len();
    }
    // OC-6, D51 a: the one other `run` name is `workspace`, in the member chain `ws`.
    assert_eq!(t.matches("run(\"workspace\"").count(), 1);
    assert!(t.find("run(\"workspace\"").unwrap() < at[0]);
    assert_eq!(t.matches("run(\"").count(), names + 1, "a `zygo hook` name outside the wiring table");
    assert_eq!(t.matches("ctx.event.subscribe(").count(), 1);
}

/// V§6.4.2: `zygo hook <name> --agent opencode [extra]`, the payload on stdin with `cwd` = `ctx.location.directory`.
#[cfg(unix)]
#[test]
fn oc2_plugin_run_sends_name_agent_and_cwd() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"res.t = await before(tool("shell", "ses-1", "c1", { command: "ls" }));
await context({ sessionID: "ses-1", agent: "build", model: { id: "read", providerID: "zygo" } });"#,
        &[],
    );
    assert_eq!(r.result["t"], Value::Null);
    assert_eq!(r.calls(), [GUARD, SUB_CALL]);
    for name in ["guard", "session-start"] {
        assert_eq!(r.stdins(name)[0]["cwd"], "/r", "{name}");
    }
}

/// V§6.4.2: a `zygo` that fails or is absent gives the empty string: no throw, no push, no change.
#[cfg(unix)]
#[test]
fn oc2_plugin_run_gives_empty_on_fail_or_missing_zygo() {
    let fx = fx();
    for mode in ["fail", "missing"] {
        let r = v2_run(
            &fx,
            r#"res.threw = await before(tool("edit", "ses-1", "c1", { path: "a" }));
res.after = (await after(fixture("tool.execute.after"))).result;
res.system = await context({ sessionID: "ses-1", agent: "build", model: { id: "lead", providerID: "zygo" } });
res.compact = await compaction({ sessionID: "ses-1" });"#,
            &[LEAD, ("STUB_MODE", mode)],
        );
        let v = &r.result;
        assert_eq!(v["threw"], Value::Null, "{mode}");
        assert_eq!(v["after"], fixture("plugin-hooks.json")["tool.execute.after"]["first"]["event"]["result"], "{mode}");
        assert_eq!(v["system"], json!([]), "{mode}");
        assert_eq!(v["compact"], json!([]), "{mode}");
        assert_eq!(r.calls().len(), if mode == "fail" { 5 } else { 0 }, "{mode}: {:?}", r.calls());
    }
}

/// K1: a `session.created` event with `data.parentID` makes a child, without it a top session; the K1 kind is final.
#[cfg(unix)]
#[test]
fn oc2_plugin_k1_session_created_decides_the_kind() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "C", parentID: "T" });
await emit("session.created", { sessionID: "T" });
res.c = await probe("C");
res.t = await probe("T");
await emit("session.created", { sessionID: "C" });
await emit("session.created", { sessionID: "T", parentID: "X" });
res.final = [await probe("C"), await probe("T")];"#,
        &[LEAD],
    );
    assert_eq!((&r.result["c"], &r.result["t"]), (&json!("child"), &json!("top")));
    assert_eq!(r.result["final"], json!(["child", "top"]));
}

/// K2: a `subagent` call enters `pending` when it passed the guards; a session first seen then is a child (K3).
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_subagent_enters_pending_after_the_guards() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
res.a = await probe("A");
res.threw = await before(tool("subagent", "T", "s1", { agent: "zygo-code" }));
res.b = await probe("B");"#,
        &[LEAD],
    );
    assert_eq!(r.result["a"], "top");
    assert_eq!(r.result["threw"], Value::Null);
    assert_eq!(r.result["b"], "child");
}

/// Item 16a: a `subagent` call that `guard` refuses does not enter `pending`.
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_a_denied_subagent_does_not_enter_pending() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"res.threw = await before(tool("subagent", "T", "s1", { agent: "zygo-code" }));
res.b = await probe("B");"#,
        &[LEAD, ("STUB_MODE", "gdeny")],
    );
    assert_eq!(r.result["threw"], "G");
    assert_eq!(r.result["b"], "top");
}

/// Item 16a: a call whose `execute.after` has `status` `error` leaves `pending`.
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_error_status_leaves_pending() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"const s = tool("subagent", "T", "s1", { agent: "zygo-code" });
await before(s);
await after(ended(s, "error", {}));
res.b = await probe("B");"#,
        &[LEAD],
    );
    assert_eq!(r.result["b"], "top");
}

/// PV4 (`holds`): the parent's `execute.after` of a `subagent` call comes before the child's `session.created`, so a
/// call with `status` `completed` stays in `pending`.
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_completed_status_stays_in_pending() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await before(fixture("tool.execute.before (subagent)"));
await after(fixture("tool.execute.after (subagent)"));
res.b = await probe("B");"#,
        &[LEAD],
    );
    assert_eq!(r.result["b"], "child");
}

/// K2: each child `session.created` event takes one call from `pending`.
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_child_created_takes_the_oldest_call() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await before(tool("subagent", "T", "s1", {}));
await before(tool("subagent", "T", "s2", {}));
await emit("session.created", { sessionID: "C1", parentID: "T" });
res.b = await probe("B");
await emit("session.created", { sessionID: "C2", parentID: "T" });
res.d = await probe("D");
await emit("session.created", { sessionID: "C3", parentID: "T" });
res.e = await probe("E");"#,
        &[LEAD],
    );
    assert_eq!([&r.result["b"], &r.result["d"], &r.result["e"]], [&json!("child"), &json!("top"), &json!("top")]);
}

/// K2: a call leaves `pending` when the 10 s window (`KIND_MS`) ends, and not before (fake clock).
#[cfg(unix)]
#[test]
fn oc2_plugin_k2_call_ends_after_the_window() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await before(tool("subagent", "T", "s1", {}));
await advance(9999);
res.a = await probe("A");
await advance(1);
res.b = await probe("B");"#,
        &[LEAD],
    );
    assert_eq!((&r.result["a"], &r.result["b"]), (&json!("child"), &json!("top")));
}

/// K3: the kind of a first sight is kept (here a `context` hook while `pending` is not empty), also after `pending`
/// becomes empty (D49 d).
#[cfg(unix)]
#[test]
fn oc2_plugin_k3_first_sight_with_pending_is_a_child() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"const s = tool("subagent", "T", "s1", {});
await before(s);
await context({ sessionID: "C", agent: "zygo-code", model: { id: "code", providerID: "zygo" } });
await after(ended(s, "error", {}));
res.c = await probe("C");
res.d = await probe("D");"#,
        &[LEAD],
    );
    assert_eq!((&r.result["c"], &r.result["d"]), (&json!("child"), &json!("top")));
}

/// K3, item 16a: a K3 child with no `session.created` event becomes a top session when the 10 s window ends, and not
/// before (fake clock).
#[cfg(unix)]
#[test]
fn oc2_plugin_k3_child_becomes_top_after_the_window() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await before(tool("subagent", "T", "s1", {}));
res.first = await probe("C");
await advance(9999);
res.mid = await probe("C");
await advance(1);
res.later = await probe("C");"#,
        &[LEAD],
    );
    let v = &r.result;
    assert_eq!([&v["first"], &v["mid"], &v["later"]], [&json!("child"), &json!("child"), &json!("top")]);
}

/// V§6.4.2, review M3: a `zygo` that does not return. The call timer (`CALL_MS`, 10 s on the fake clock) kills it and
/// the call gives the empty string: no throw; the hook ends only when the timer runs.
#[cfg(unix)]
#[test]
fn oc2_plugin_run_gives_empty_when_zygo_does_not_return() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"res.order = [];
const p = before(tool("shell", "T", "c1", { command: "ls" })).then((t) => (res.order.push("settled"), t));
await until(() => calls().includes("hook guard"));
await advance(9999);
res.order.push("advance 9999");
await advance(1);
res.threw = await p;"#,
        &[LEAD, ("STUB_MODE", "hang")],
    );
    assert_eq!(r.result["order"], json!(["advance 9999", "settled"]));
    assert_eq!(r.result["threw"], Value::Null);
    assert_eq!(r.calls(), [GUARD]);
}

/// K3: the `session.created` event replaces a K3 kind, in both directions.
#[cfg(unix)]
#[test]
fn oc2_plugin_k3_session_created_replaces_the_kind() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"const s = tool("subagent", "T", "s1", {});
await before(s);
res.c0 = await probe("C");
await emit("session.created", { sessionID: "C" });
res.c1 = await probe("C");
await after(ended(s, "error", {}));
res.e0 = await probe("E");
await emit("session.created", { sessionID: "E", parentID: "T" });
res.e1 = await probe("E");"#,
        &[LEAD],
    );
    let v = &r.result;
    assert_eq!([&v["c0"], &v["c1"], &v["e0"], &v["e1"]], [&json!("child"), &json!("top"), &json!("top"), &json!("child")]);
}

/// V§6.4.5 step 5: a `guard` deny throws its reason.
#[cfg(unix)]
#[test]
fn oc2_plugin_guard_deny_throws_the_reason() {
    let fx = fx();
    let r = v2_run(&fx, r#"res.threw = await before(tool("shell", "T", "c1", { command: "ls" }));"#, &[LEAD, ("STUB_MODE", "gdeny")]);
    assert_eq!(r.result["threw"], "G");
    assert_eq!(r.calls(), [GUARD]);
}

// ---- SL-17: the lead check of `plan_status` in `execute.before` (SL§6.7, SL§6.9; V§6.4.5 step 4; item 37) ----

#[cfg(unix)]
const WORK_STATUS: &str = "hook work --agent opencode --event status";

/// The payload that the plugin sends to `zygo hook work --event status` for the `zygo_plan_status` call `c1` of
/// session `sid` with the text `x` (V§6.4.2): the tool payload, `agent_id` (the session id) and `cwd`.
fn status_payload(sid: &str) -> Value {
    json!({
        "input": {"tool": "zygo_plan_status", "sessionID": sid, "callID": "c1", "agent": "build"},
        "output": {"args": {"text": "x"}},
        "agent_id": sid,
        "cwd": "/r",
    })
}

/// The stdout of `zygo hook work --agent opencode --event status` for the payload `v`: its hook input goes through
/// the descriptor's `normalize`, as in the binary.
fn status_reply(v: &Value) -> String {
    let t = tempfile::tempdir().unwrap();
    let sd = SessionDir::new(t.path().to_path_buf());
    work_plugin(&sd);
    let mut input = hook_input(v);
    input.cli_event = Some("status".into());
    zygo_work::hooks::run_with(&input, &guard_ctx(&sd, t.path().join("usage.db"), &no_config)).unwrap().to_stdout()
}

/// PH-24: the hook `work` is of the plugin `zygo-work` of the default set: the session's `plugins.json` names its build
/// (`scripts/build-plugins.sh`, in `$ZYGO_PLUGINS_DIR` or `target/plugins`), as a launch writes it; the digest is a
/// hash of the component bytes.
fn work_plugin(sd: &SessionDir) {
    use std::hash::{Hash, Hasher};
    let built = std::env::var_os("ZYGO_PLUGINS_DIR")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"));
    let dir = built.join("zygo-work");
    let wasm = std::fs::read(dir.join("zygo/plugin.wasm")).expect("the build of zygo-work: run scripts/build-plugins.sh");
    let mut h = std::collections::hash_map::DefaultHasher::new();
    wasm.hash(&mut h);
    let plugin = zygo_core::plugin_set::ActivePlugin {
        name: "zygo-work".into(),
        marketplace: "zygo-default-set".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: Some("work_units".into()),
        store_dir: dir,
        config: String::new(),
    };
    zygo_core::plugin_set::ActiveSet { set_id: "default-set".into(), plugins: vec![plugin], toggles: vec!["work_units".into()] }.save(sd).unwrap();
}

/// [v2_run_with] with [V2_STUB] and one more line: a `work --event status` call prints `reply`.
#[cfg(unix)]
fn v2_run_status(fx: &Fx, reply: &str, script: &str, env: &[(&str, &str)]) -> NodeRun {
    use std::os::unix::fs::PermissionsExt;
    let stub = fx.root.join("zygo-stub-status");
    std::fs::write(&stub, format!("{V2_STUB}if [ \"$2 $6\" = \"work status\" ]; then printf '%s' \"$STATUS_REPLY\"; fi\n")).unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut env = env.to_vec();
    env.push(("STATUS_REPLY", reply));
    v2_run_with(fx, &stub, script, &env)
}

/// SL§6.9: the plugin's tool name is the descriptor's name of `plan_status`; the check is in `execute.before`, after
/// the `pre-tool` queue and before `guard`.
#[test]
fn oc2_planstatus_plugin_names_the_descriptor_tool() {
    let name = ("opencode".parse::<Agent>().unwrap().spec().mcp_tool)(SERVER, PLAN_STATUS);
    assert_eq!(TEMPLATE.matches(&format!("const PLAN_STATUS = \"{name}\";")).count(), 1);
    let at = |p: &str| TEMPLATE.find(p).unwrap_or_else(|| panic!("{p}"));
    let step = at("if (event.tool === PLAN_STATUS && k === \"child\") {");
    assert!(at("// Step 2: queued") < step && step < at("// Step 5.") && step < at("ctx.tool.hook(\"execute.after\""));
}

/// SL§6.7: the `agent_id` key that the plugin adds reaches `zygo hook work --event status` through `normalize`, so the
/// reply is the lead-only refusal; with no `agent_id` key there is no reply.
#[test]
fn oc2_planstatus_agent_id_reaches_the_work_hook() {
    let reply: Value = serde_json::from_str(&status_reply(&status_payload("C"))).unwrap();
    assert_eq!(reply["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(reply["hookSpecificOutput"]["permissionDecisionReason"], zygo_work::hooks::STATUS_LEAD_ONLY);
    let mut top = status_payload("T");
    top.as_object_mut().unwrap().remove("agent_id");
    assert_eq!(status_reply(&top), "");
}

/// SL§6.7, V§6.4.5 step 4: a `zygo_plan_status` call of a child session runs `zygo hook work --event status` with the
/// payload of [status_payload] and throws the reason of the `deny` reply, the text of SL§6.7; `guard` does not run.
#[cfg(unix)]
#[test]
fn oc2_planstatus_child_call_throws_the_lead_only_text_and_makes_no_guard_call() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "C", parentID: "T" });
res.threw = await before(tool("zygo_plan_status", "C", "c1", { text: "x" }));"#;
    let r = v2_run_status(&fx, &status_reply(&status_payload("C")), script, &[LEAD]);
    assert_eq!(r.result["threw"], zygo_work::hooks::STATUS_LEAD_ONLY);
    assert_eq!(r.calls(), [WORK_STATUS]);
    assert_eq!(r.stdins("work"), [status_payload("C")]);
}

/// SL§6.7: a `zygo_plan_status` call of a top session (K1, and K3 with no open `subagent` call) makes no
/// `work --event status` call and reaches `guard`.
#[cfg(unix)]
#[test]
fn oc2_planstatus_top_call_makes_no_status_call_and_reaches_guard() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "T" });
res.top = await before(tool("zygo_plan_status", "T", "c1", { text: "x" }));
res.k3 = await before(tool("zygo_plan_status", "U", "c2", { text: "x" }));"#;
    let r = v2_run_status(&fx, &status_reply(&status_payload("T")), script, &[LEAD]);
    assert_eq!((&r.result["top"], &r.result["k3"]), (&Value::Null, &Value::Null));
    assert_eq!(r.calls(), [GUARD, GUARD]);
}

/// SL§6.9: in a child session each other tool, also another form of the name, makes no `work --event status` call.
#[cfg(unix)]
#[test]
fn oc2_planstatus_other_tool_in_a_child_makes_no_status_call() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "C", parentID: "T" });
res.threw = [];
for (const [i, t] of ["shell", "zygo_work_verdict", "plan_status", "mcp__zygo__plan_status", "zygo_plan_status_x"].entries()) {
  res.threw.push(await before(tool(t, "C", "c" + i, {})));
}"#;
    let r = v2_run_status(&fx, &status_reply(&status_payload("C")), script, &[LEAD]);
    assert_eq!(r.result["threw"], json!([null, null, null, null, null]));
    assert_eq!(r.calls(), [GUARD; 5]);
}

/// Item 13, V§6.4.5: the steps of `execute.before` in order with step 4 in its place. A member's child session sends
/// no `pre-tool` for `zygo_plan_status` (step 2) and it runs `work --event status`
/// (step 4), then `guard` (step 5), because a reply that is not a `deny` does not stop the call.
#[cfg(unix)]
#[test]
fn oc2_planstatus_steps_run_in_order() {
    let fx = fx();
    let script = r#"await until(() => calls().includes("--event session"));
await emit("session.created", { sessionID: "C", parentID: "T" });
res.threw = await before(tool("zygo_plan_status", "C", "c1", { text: "x" }));"#;
    let r = v2_run_status(&fx, "", script, &[MEMBER, LEAD]);
    assert_eq!(r.result["threw"], Value::Null);
    let calls: Vec<&str> = r.calls().into_iter().filter(|l| !l.starts_with("hook workspace")).collect();
    assert_eq!(calls, [WORK_STATUS, GUARD]);
    assert!(!r.calls.contains("--event pre-tool"), "{}", r.calls);
}

/// D77 (t), V§6.4.5 step 4: the check fails open. When `zygo hook work --event status` exits with an error, or its
/// reply is not JSON, a child's `zygo_plan_status` call does not throw and goes on to `guard`.
#[cfg(unix)]
#[test]
fn oc2_planstatus_child_call_goes_on_to_guard_when_the_status_hook_fails() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "C", parentID: "T" });
res.threw = await before(tool("zygo_plan_status", "C", "c1", { text: "x" }));"#;
    let deny = status_reply(&status_payload("C"));
    for (reply, env) in [(deny.as_str(), vec![LEAD, ("STUB_MODE", "fail")]), ("not json", vec![LEAD])] {
        let r = v2_run_status(&fx, reply, script, &env);
        assert_eq!(r.result["threw"], Value::Null, "{reply}");
        assert_eq!(r.calls(), [WORK_STATUS, GUARD], "{reply}");
    }
}

/// V§6.4.2: the `execute.before` payload of the recorded event.
#[cfg(unix)]
#[test]
fn oc2_plugin_before_payload_form() {
    let fx = fx();
    let r = v2_run(&fx, r#"await before(fixture("tool.execute.before"));"#, &[LEAD]);
    let e = &fixture("plugin-hooks.json")["tool.execute.before"]["first"]["event"];
    let want = json!({
        "input": {"tool": e["tool"], "sessionID": e["sessionID"], "callID": e["id"], "agent": e["agent"]},
        "output": {"args": e["input"]},
        "cwd": "/r",
    });
    assert_eq!(r.stdins("guard"), [want]);
}

/// Item 16a, V§6.4.2: the `execute.after` text for each tool kind of the recorded events, and for no text.
#[cfg(unix)]
#[test]
fn oc2_plugin_after_text_rule() {
    let fx = fx();
    let keys =
        ["tool.execute.after", "tool.execute.after (MCP tool through execute)", "tool.execute.after (subagent)", "tool.execute.after (execute)"];
    let r = v2_run(
        &fx,
        &format!(
            r#"for (const k of {keys}) await after(fixture(k));
await after(ended(tool("read", "T", "r1", {{}}), "completed", {{ content: [{{ type: "file", url: "u" }}] }}));
await after(ended(tool("shell", "T", "r2", {{}}), "error", undefined));"#,
            keys = serde_json::to_string(&keys).unwrap()
        ),
        &[("STUB_MODE", "plain")],
    );
    let h = fixture("plugin-hooks.json");
    let ev = |k: &str| h[k]["first"]["event"].clone();
    let parts = |k: &str| {
        let content = ev(k)["result"]["content"].clone();
        content
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["type"] == "text")
            .map(|p| p["text"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let want = [
        ev(keys[0])["result"]["output"]["output"].as_str().unwrap().to_string(),
        ev(keys[1])["result"]["output"].as_str().unwrap().to_string(),
        parts(keys[2]),
        parts(keys[3]),
        String::new(),
        String::new(),
    ];
    let trim = r.stdins("trim");
    let got: Vec<String> = trim.iter().map(|s| s["output"]["output"].as_str().expect("a string").to_string()).collect();
    assert_eq!(got, want);
    assert!(!want[2].is_empty() && !want[3].is_empty());
    let e = ev(keys[0]);
    assert_eq!(
        trim[0]["input"],
        json!({"tool": "shell", "sessionID": e["sessionID"], "callID": e["id"], "agent": e["agent"], "args": e["input"], "status": "completed"})
    );
}

/// V§6.4.5 `execute.after` step 2: the `trim` view replaces `event.result.content`; the other keys stay.
#[cfg(unix)]
#[test]
fn oc2_plugin_after_replaces_the_content() {
    let fx = fx();
    let r = v2_run(&fx, r#"res.result = (await after(fixture("tool.execute.after"))).result;"#, &[]);
    let mut want = fixture("plugin-hooks.json")["tool.execute.after"]["first"]["event"]["result"].clone();
    want["content"] = json!("VIEW");
    assert_eq!(r.result["result"], want);
}

/// V§6.4.5 `execute.after` steps 2 and 3: `trim`, then `work`.
#[cfg(unix)]
#[test]
fn oc2_plugin_after_runs_trim_then_work() {
    let fx = fx();
    let r = v2_run(&fx, r#"await after(fixture("tool.execute.after"));"#, &[LEAD]);
    assert_eq!(r.calls(), ["hook trim --agent opencode", "hook work --agent opencode"]);
}

/// V§6.4.6, T§7.2: a `zygo/` model only; the main role runs `session-start`, each other case `--event subagent`;
/// the reply is pushed as `{ type: "text", text }`.
#[cfg(unix)]
#[test]
fn oc2_plugin_context_receiver_rule() {
    let fx = fx();
    let script = r#"const c = (id, providerID) => context({ sessionID: "ses-2", agent: "build", model: { id, providerID } });
res.lead = await c("lead", "zygo");
res.lead_effort = await c("lead#medium", "zygo");
res.lead_pin_effort = await c("lead@anthropic#high", "zygo");
res.lead_effort_pin = await c("lead#medium@anthropic", "zygo");
res.code = await c("code", "zygo");
res.code_effort = await c("code#medium", "zygo");
res.other = await c("lead", "anthropic");"#;
    let r = v2_run(&fx, script, &[LEAD]);
    assert_eq!(r.result["lead"], json!([{"type": "text", "text": "TEXT"}]));
    assert_eq!(r.result["lead_effort"], json!([{"type": "text", "text": "TEXT"}]));
    assert_eq!(r.result["lead_pin_effort"], json!([{"type": "text", "text": "TEXT"}]));
    assert_eq!(r.result["lead_effort_pin"], json!([{"type": "text", "text": "TEXT"}]));
    assert_eq!(r.result["code"], json!([{"type": "text", "text": "TEXTsubagent"}]));
    assert_eq!(r.result["code_effort"], json!([{"type": "text", "text": "TEXTsubagent"}]));
    assert_eq!(r.result["other"], json!([]));
    assert_eq!(r.calls(), [MAIN_CALL, MAIN_CALL, MAIN_CALL, MAIN_CALL, SUB_CALL, SUB_CALL]);
    assert_eq!(
        r.stdins("session-start")[0],
        json!({"input": {"sessionID": "ses-2", "agent": "build", "model": {"providerID": "zygo", "id": "lead"}}, "output": {}, "cwd": "/r"})
    );
    for env in [&[][..], &[("ZYGO_MAIN_ROLE", "")][..]] {
        let r = v2_run(&fx, script, env);
        assert_eq!(r.calls(), [SUB_CALL, SUB_CALL, SUB_CALL, SUB_CALL, SUB_CALL, SUB_CALL], "{env:?}");
    }
}

/// V§6.4.7: `pre-compact`; the reply is pushed as a text block.
#[cfg(unix)]
#[test]
fn oc2_plugin_compaction_pushes_the_text() {
    let fx = fx();
    let r = v2_run(&fx, r#"res.system = await compaction({ sessionID: "ses-10", agent: "build", model: { id: "lead", providerID: "zygo" } });"#, &[]);
    assert_eq!(r.result["system"], json!([{"type": "text", "text": "KEEP"}]));
    assert_eq!(r.calls(), ["hook pre-compact --agent opencode"]);
    assert_eq!(r.stdins("pre-compact"), [json!({"input": {"sessionID": "ses-10"}, "output": {}, "cwd": "/r"})]);
}

/// Item 14 (D49 m): the recorded `shell` events through the plugin, then `normalize`: `Bash` with its input and, after
/// the call, `tool_response.stdout`.
#[cfg(unix)]
#[test]
fn oc2_plugin_normalize_maps_the_shell_payload_of_the_fixture() {
    let fx = fx();
    let r = v2_run(&fx, r#"await before(fixture("tool.execute.before")); await after(fixture("tool.execute.after"));"#, &[("STUB_MODE", "plain")]);
    let h = fixture("plugin-hooks.json");
    let args = &h["tool.execute.before"]["first"]["event"]["input"];
    let pre = normalize(r.stdins("guard")[0].clone());
    assert_eq!((&pre["tool_name"], &pre["hook_event_name"], &pre["tool_input"]), (&json!("Bash"), &json!("PreToolUse"), args));
    let post = normalize(r.stdins("trim")[0].clone());
    assert_eq!((&post["tool_name"], &post["hook_event_name"]), (&json!("Bash"), &json!("PostToolUse")));
    assert_eq!(post["tool_response"], json!({"stdout": h["tool.execute.after"]["first"]["event"]["result"]["output"]["output"]}));
    assert_eq!(hook_input(&r.stdins("trim")[0]).tool_name.as_deref(), Some("Bash"));
}

/// V§6.4.1: `setup` registers the hooks and returns the stop function; it calls no `zygo` and waits for none.
#[cfg(unix)]
#[test]
fn oc2_plugin_setup_does_not_wait_for_zygo() {
    let fx = fx();
    let r = v2_run(&fx, "", &[LEAD]);
    let s = &r.result["setup"];
    assert_eq!(s["id"], "zygo");
    assert_eq!(s["stop"], "function");
    assert_eq!(s["calls"], "");
    assert_eq!(s["hooks"], json!(["session.compaction", "session.context", "session.prompt", "tool.execute.after", "tool.execute.before"]));
    assert_eq!(r.result["synthetic"], json!([]));
}

// FX-9 review F2, through the V2 plugin: end to end through the real plugin and the real hook, M§8a item 1: the item 8
// of an OpenCode session is fixed at its first main-role request and is the same in a later request after a member
// joins.
#[cfg(unix)]
#[test]
fn oc2_plugin_context_item_8_fixed_per_session_end_to_end() {
    use zygo_core::session_view::{Member, ViewWorkspace};
    use zygo_workspace::state::{MemberRecord, Phase, Store};
    const WS_ID: &str = "0123456789abcdef";
    let fx = fx();
    // Not `S1`: `ctx`, which builds the plugin, saves its own view there.
    let sd = SessionDir::new(fx.paths.sessions_dir.join("S2"));
    sd.create().unwrap();
    let marker = ViewWorkspace { member: Member { ws_id: WS_ID.into(), pane: "kaaaaaaaa".into(), ..Default::default() }, ..Default::default() };
    SessionView {
        session: "S2".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        workspace: Some(marker),
        mail: true,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    let members = |names: &[(&str, &str)]| {
        let root = fx.root.join("app");
        Store::open(&fx.paths, WS_ID)
            .update(Duration::from_secs(5), &mut |ws| {
                ws.name = "app".into();
                ws.tmux_session = "zygo-app".into();
                ws.common_dir = root.join(".git");
                ws.main_root = root.clone();
                ws.loadout = "solo".into();
                ws.phase = Phase::Up;
                ws.members = names
                    .iter()
                    .map(|(k, n)| {
                        (k.to_string(), MemberRecord { name: Some(n.to_string()), ..MemberRecord::new("opencode".parse::<Agent>().unwrap()) })
                    })
                    .collect();
                Ok(())
            })
            .unwrap();
    };
    let sd_root = sd.root.to_string_lossy().into_owned();
    let home = fx.root.join("home").to_string_lossy().into_owned();
    let request = |session: &str| {
        let r = v2_run_with(
            &fx,
            Path::new(env!("CARGO_BIN_EXE_stub-hook")),
            r#"res.system = await context({ sessionID: process.env.SID, agent: "build", model: { id: "lead", providerID: "zygo" } });"#,
            &[LEAD, ("SID", session), ("ZYGO_SESSION_DIR", &sd_root), ("ZYGO_STUB_HOOK_PATHS", &home), ("HOME", &home)],
        );
        r.result["system"].clone()
    };
    members(&[("kaaaaaaaa", "elena"), ("kbbbbbbbb", "kai")]);
    let first = request("ses_E2E");
    let text = first[0]["text"].as_str().unwrap().to_string();
    assert!(text.contains("Workspace mail: you are `elena` in workspace `app`. Members: `elena, kai`."), "{text}");
    assert!(zygo_hooks::session_start::item_path(&sd, "ses_E2E").unwrap().is_file());
    members(&[("kaaaaaaaa", "elena"), ("kbbbbbbbb", "kai"), ("kcccccccc", "lena")]);
    assert_eq!(request("ses_E2E"), first);
    let other = request("ses_E2F");
    assert!(other[0]["text"].as_str().unwrap().contains("Members: `elena, kai, lena`."), "{other}");
}

// ---- OC-6: the workspace member of the V2 plugin (V§6.4.4, V§6.4.5 steps 1 and 2, `execute.after` step 1, V§6.4.8;
// V§13 items 13, 16a). Each test checks the order inside the one member chain (`ws_calls`) only; calls that are not on
// the chain run in parallel processes, and a test orders them against the chain only where the plugin waits (D51 s).

#[cfg(unix)]
const MEMBER: (&str, &str) = ("ZYGO_WORKSPACE", "0123456789abcdef");

/// The `sessionID` of each `workspace` call of `event`, in chain order (`null` for a payload with none).
#[cfg(unix)]
fn ws_ids(r: &NodeRun, event: &str) -> Vec<Value> {
    r.ws_calls().iter().zip(r.ws_payloads()).filter(|(e, _)| **e == event).map(|(_, p)| p.get("sessionID").cloned().unwrap_or(Value::Null)).collect()
}

/// V§6.4.4 "Load", PV8 `holds`: `setup` sends `--event session` with no session id, and does not wait for it.
#[cfg(unix)]
#[test]
fn oc2_member_load_sends_session_with_no_id() {
    let fx = fx();
    let r = v2_run(&fx, "", &[MEMBER]);
    assert_eq!(r.ws_calls(), ["session"]);
    assert_eq!(r.ws_payloads(), [json!({"cwd": "/r"})]);
}

/// V§6.4.4: only a member (`ZYGO_WORKSPACE` set) calls `zygo hook workspace`.
#[cfg(unix)]
#[test]
fn oc2_member_not_a_member_sends_no_workspace_call() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "T" });
await emit("session.execution.started", { sessionID: "T" });
const s = tool("subagent", "T", "s1", {});
await before(s);
await after(ended(s));
await before(tool("shell", "T", "c1", { command: "ls" }));
await prompt(fixture("session.prompt"));
await emit("session.execution.succeeded", { sessionID: "T" });"#;
    for env in [&[("STUB_MODE", "mail")][..], &[("STUB_MODE", "mail"), ("ZYGO_WORKSPACE", "")][..]] {
        let r = v2_run(&fx, script, env);
        assert!(r.ws_calls().is_empty(), "{env:?}: {:?}", r.calls());
        assert!(r.calls().iter().any(|c| *c == GUARD), "{env:?}");
        assert_eq!(r.result["synthetic"], json!([]), "{env:?}");
    }
}

/// V§6.4.4 "Activation", "Main session": a top session is activated by `session.created`, by
/// `session.execution.started` and by the prompt hook; the last one is the main session; one `session` call for each
/// change, none for a repeat.
#[cfg(unix)]
#[test]
fn oc2_member_main_session_is_the_last_activated_top_session() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "A" });
await emit("session.created", { sessionID: "A" });
await emit("session.created", { sessionID: "B" });
await emit("session.execution.started", { sessionID: "A" });
await prompt({ sessionID: "B", messageID: "m1", prompt: { text: "x", files: [] } });
await prompt({ sessionID: "B", messageID: "m2", prompt: { text: "y", files: [] } });
await emit("session.execution.started", { sessionID: "A" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "session", "session", "prompt", "session", "message", "message", "session"]);
    assert_eq!(ws_ids(&r, "session"), [Value::Null, json!("A"), json!("B"), json!("A"), json!("B"), json!("A")]);
    assert_eq!(ws_ids(&r, "prompt"), [json!("A")]);
}

/// V§6.4.4: a child (K1 by `data.parentID`, K3 by a first sight while `pending` is not empty) is never activated and
/// never sent; its turn still makes the member busy, with the main session's id.
#[cfg(unix)]
#[test]
fn oc2_member_a_child_is_never_the_main_session() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
await emit("session.created", { sessionID: "C", parentID: "T" });
await emit("session.execution.started", { sessionID: "C" });
await prompt({ sessionID: "C", messageID: "m1", prompt: { text: "x", files: [] } });
await before(tool("subagent", "T", "s1", {}));
await prompt({ sessionID: "K", messageID: "m2", prompt: { text: "y", files: [] } });
await emit("session.execution.started", { sessionID: "K" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "pre-tool"]);
    assert_eq!(ws_ids(&r, "session"), [Value::Null, json!("T")]);
    assert_eq!(ws_ids(&r, "prompt"), [json!("T")]);
}

/// V§6.4.4 "Deleted": a deleted session is never the main session; a deleted main session gives the main session to
/// the newest top session that is not deleted; with none left, nothing is sent.
#[cfg(unix)]
#[test]
fn oc2_member_deleted_session_is_never_main() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "A" });
await emit("session.created", { sessionID: "B" });
await emit("session.deleted", { sessionID: "B" });
await emit("session.deleted", { sessionID: "A" });
await emit("session.execution.started", { sessionID: "B" });
await emit("session.execution.succeeded", { sessionID: "B" });
await emit("session.created", { sessionID: "C" });"#,
        &[MEMBER],
    );
    assert_eq!(ws_ids(&r, "session"), [Value::Null, json!("A"), json!("B"), json!("A"), json!("C")]);
    assert_eq!(r.ws_calls(), ["session", "session", "session", "session", "prompt", "stop", "session"]);
    assert_eq!(ws_ids(&r, "prompt"), [Value::Null]);
}

/// Item 13, item 16a: the order of `fixtures/opencode/event-order-subagent.txt:19-25`. The child ends after its
/// parent; the hold keeps the member busy until the parent starts again: one `prompt`, one `stop`.
#[cfg(unix)]
#[test]
fn oc2_member_turn_set_child_ends_after_its_parent() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "P" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.created", { sessionID: "C", parentID: "P" });
await emit("session.execution.started", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "P" });
await emit("session.execution.succeeded", { sessionID: "C" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.execution.succeeded", { sessionID: "P" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "stop"]);
}

/// Item 16a: the child ends while its parent's turn runs; the parent's end leaves the hold open, and the parent's next
/// turn ends it.
#[cfg(unix)]
#[test]
fn oc2_member_hold_child_ends_while_parent_runs() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "P" });
await emit("session.created", { sessionID: "C", parentID: "P" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.execution.started", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "P" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.execution.succeeded", { sessionID: "P" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "stop"]);
}

/// Item 13: the hold ends 10 s (`HOLD_MS`, fake clock) after the turn set became empty, and not before. The waited
/// `pre-tool` of a `subagent` call marks the chain position at 9999 ms.
#[cfg(unix)]
#[test]
fn oc2_member_hold_ends_10_s_after_the_turn_set_empties() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "P" });
await emit("session.created", { sessionID: "C", parentID: "P" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.execution.started", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "P" });
await emit("session.execution.succeeded", { sessionID: "C" });
await advance(9999);
await before(tool("subagent", "P", "mark", {}));
await advance(1);"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "pre-tool", "stop"]);
    assert_eq!(ws_ids(&r, "stop"), [json!("P")]);
}

/// V§6.4.4 "Hold": the 10 s count starts again at the last moment at which the turn set had a session.
#[cfg(unix)]
#[test]
fn oc2_member_hold_window_counts_from_the_last_session_in_the_turn_set() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "P" });
await emit("session.created", { sessionID: "C", parentID: "P" });
await emit("session.execution.started", { sessionID: "P" });
await emit("session.execution.started", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "P" });
await emit("session.execution.succeeded", { sessionID: "C" });
await prompt({ sessionID: "P", messageID: "m1", prompt: { text: "x", files: [] } });
await advance(6000);
await emit("session.execution.started", { sessionID: "X" });
await emit("session.execution.succeeded", { sessionID: "X" });
await advance(9999);
await prompt({ sessionID: "X", messageID: "m2", prompt: { text: "y", files: [] } });
await advance(1);"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "message", "session", "message", "stop"]);
    assert_eq!(ws_ids(&r, "stop"), [json!("X")]);
}

/// Item 16, PV5 `holds`: `session.execution.interrupted` and `session.execution.failed` (the names of `PV5.events`)
/// end a turn as `session.execution.succeeded` does.
#[cfg(unix)]
#[test]
fn oc2_member_interrupted_and_failed_end_the_turn() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "A" });
await emit("session.execution.started", { sessionID: "A" });
await emit("session.execution.interrupted", { sessionID: "A" });
await emit("session.execution.started", { sessionID: "A" });
await emit("session.execution.failed", { sessionID: "A" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "stop", "prompt", "stop"]);
}

/// V§6.4.4 "Signals": `prompt` and `stop` carry the main session's id, or no id when there is no main session; only a
/// change of the busy state sends a signal.
#[cfg(unix)]
#[test]
fn oc2_member_signals_carry_the_main_session_id() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "A" });
await emit("session.execution.started", { sessionID: "A" });
await emit("session.execution.started", { sessionID: "A" });
await emit("session.execution.succeeded", { sessionID: "A" });
await emit("session.execution.succeeded", { sessionID: "A" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "prompt", "stop"]);
    assert_eq!((ws_ids(&r, "prompt"), ws_ids(&r, "stop")), (vec![json!("A")], vec![json!("A")]));
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "C", parentID: "T" });
await emit("session.execution.started", { sessionID: "C" });
await emit("session.execution.succeeded", { sessionID: "C" });
await before(tool("subagent", "C", "mark", {}));
await advance(10000);"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "prompt", "pre-tool", "stop"]);
    assert_eq!((ws_ids(&r, "prompt"), ws_ids(&r, "stop")), (vec![Value::Null], vec![Value::Null]));
}

/// V§6.4.5 step 1: a member's `subagent` call waits for `pre-tool` with `tool_name` `Agent`; then the guards run, and
/// the call enters `pending` (step 6).
#[cfg(unix)]
#[test]
fn oc2_member_before_subagent_waits_for_pre_tool_then_guards() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
res.threw = await before(tool("subagent", "T", "s1", {}));
res.b = await probe("B");"#,
        &[MEMBER, LEAD],
    );
    assert_eq!(r.result["threw"], Value::Null);
    assert_eq!(r.result["b"], "child");
    assert_eq!(r.ws_calls(), ["session", "session", "pre-tool"]);
    assert_eq!(r.ws_payloads()[2], json!({"sessionID": "T", "tool_name": "Agent", "cwd": "/r"}));
    let calls = r.calls();
    let pre = calls.iter().position(|c| c.ends_with("--event pre-tool")).unwrap();
    let guard = calls.iter().position(|c| *c == GUARD).unwrap();
    assert!(pre < guard, "{calls:?}");
}

/// V§6.4.5 step 1: a `deny` reply throws its reason before `guard`; the call is not counted (no
/// `tool-end`) and does not enter `pending`.
#[cfg(unix)]
#[test]
fn oc2_member_before_subagent_deny_throws_before_the_guards() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
const s = tool("subagent", "T", "s1", {});
res.threw = await before(s);
res.calls = calls();
await after(ended(s));
res.b = await probe("B");"#,
        &[MEMBER, LEAD, ("STUB_MODE", "agentdeny")],
    );
    assert_eq!(r.result["threw"], "WS");
    let first = r.result["calls"].as_str().unwrap();
    assert!(!first.contains("hook guard"), "{first}");
    assert_eq!(r.result["b"], "top");
    assert_eq!(r.ws_calls(), ["session", "session", "pre-tool", "pre-tool"]);
    let tools: Vec<Value> = r.ws_payloads()[2..].iter().map(|p| p["tool_name"].clone()).collect();
    assert_eq!(tools, [json!("Agent"), json!("zygo_plan_status")]);
}

/// V§6.4.5 step 1 is for each session: a child's `subagent` call sends `pre-tool` too.
#[cfg(unix)]
#[test]
fn oc2_member_before_subagent_in_a_child_still_sends_pre_tool() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "C", parentID: "T" });
res.threw = await before(tool("subagent", "C", "s1", {}));"#,
        &[MEMBER],
    );
    assert_eq!(r.result["threw"], Value::Null);
    assert_eq!(r.ws_calls(), ["session", "pre-tool"]);
    assert_eq!(r.ws_payloads()[1], json!({"sessionID": "C", "tool_name": "Agent", "cwd": "/r"}));
}

/// V§6.4.5 step 2: another tool queues `pre-tool` with the OpenCode tool name and does not wait: here the chain hangs
/// (`wshang`), and `guard` still runs and `before` returns. Each hung call ends with `advance(10000)` (D51 s).
#[cfg(unix)]
#[test]
fn oc2_member_before_other_tool_queues_pre_tool_without_wait() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await until(() => calls().includes("--event session"));
res.threw = await before(tool("shell", "T", "c1", { command: "ls" }));
res.calls = calls();
await advance(10000);
await until(() => calls().includes("--event pre-tool"));
await advance(10000);"#,
        &[MEMBER, ("STUB_MODE", "wshang")],
    );
    assert_eq!(r.result["threw"], Value::Null);
    let first = r.result["calls"].as_str().unwrap();
    assert!(first.contains(GUARD) && !first.contains("--event pre-tool"), "{first}");
    assert_eq!(r.ws_calls(), ["session", "pre-tool"]);
    assert_eq!(r.ws_payloads()[1], json!({"sessionID": "T", "tool_name": "shell", "cwd": "/r"}));
}

/// V§6.4.5 step 2: no `pre-tool` for another tool in a child session.
#[cfg(unix)]
#[test]
fn oc2_member_before_other_tool_in_a_child_sends_no_pre_tool() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "C", parentID: "T" });
const s = tool("shell", "C", "c1", { command: "ls" });
await before(s);
await after(ended(s));"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session"]);
    assert!(r.calls().contains(&GUARD));
}

/// Item 13, V§6.4.5: the steps of `execute.before` in order. An `edit` in a top session queues `pre-tool` and runs
/// `guard`, while the chain hangs; a `subagent` call waits for its `pre-tool` behind the queued
/// calls, and only then runs `guard` and enters `pending`. Step 4 runs only for a child session; its place is proven by
/// `oc2_planstatus_steps_run_in_order` and `oc2_planstatus_plugin_names_the_descriptor_tool`.
#[cfg(unix)]
#[test]
fn oc2_member_six_steps_in_order() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"const n = (re) => (calls().match(re) || []).length;
await until(() => calls().includes("--event session"));
res.edit = await before(tool("edit", "T", "e1", { path: "a", oldString: "x", newString: "y" }));
res.first = calls();
const p = before(tool("subagent", "T", "s1", {}));
await advance(10000);
await until(() => n(/--event pre-tool/g) === 1);
res.g1 = n(/^hook guard /gm);
await advance(10000);
await until(() => n(/--event pre-tool/g) === 2);
res.g2 = n(/^hook guard /gm);
await advance(10000);
res.sub = await p;
res.g3 = n(/^hook guard /gm);
res.b = await probe("B");"#,
        &[MEMBER, LEAD, ("STUB_MODE", "wshang")],
    );
    let v = &r.result;
    assert_eq!((&v["edit"], &v["sub"]), (&Value::Null, &Value::Null));
    let first: Vec<&str> = v["first"].as_str().unwrap().lines().filter(|l| !l.starts_with("hook workspace")).collect();
    assert_eq!(first, [GUARD]);
    assert!(!v["first"].as_str().unwrap().contains("--event pre-tool"));
    assert_eq!([&v["g1"], &v["g2"], &v["g3"]], [&json!(1), &json!(1), &json!(2)]);
    assert_eq!(v["b"], "child");
    assert_eq!(r.ws_calls(), ["session", "pre-tool", "pre-tool"]);
    let tools: Vec<Value> = r.ws_payloads()[1..].iter().map(|p| p["tool_name"].clone()).collect();
    assert_eq!(tools, [json!("edit"), json!("Agent")]);
}

/// V§6.4.5 `execute.after` step 1: a counted call queues `tool-end` with its session id, once; a call that was not
/// counted (no `before`, or a child's call) queues none.
#[cfg(unix)]
#[test]
fn oc2_member_after_counted_call_queues_tool_end_first() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
await emit("session.created", { sessionID: "C", parentID: "T" });
const s = tool("shell", "T", "c1", { command: "ls" });
await before(s);
await after(ended(s));
await after(ended(s));
await after(ended(tool("shell", "T", "c2", {})));
const c = tool("shell", "C", "c3", {});
await before(c);
await after(ended(c));"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "pre-tool", "tool-end"]);
    assert_eq!(r.ws_payloads()[3], json!({"sessionID": "T", "cwd": "/r"}));
}

/// V§6.4.2: the chain keeps the decision order when `zygo` fails, is absent or does not return (each hung call ends
/// with `advance(10000)`).
#[cfg(unix)]
#[test]
fn oc2_member_chain_keeps_its_order_when_zygo_fails_or_hangs() {
    let fx = fx();
    let script = r#"await emit("session.created", { sessionID: "T" });
await emit("session.execution.started", { sessionID: "T" });
const s = tool("shell", "T", "c1", { command: "ls" });
res.threw = await before(s);
await after(ended(s));
await emit("session.execution.succeeded", { sessionID: "T" });
if (process.env.STUB_MODE === "wshang") {
  for (let i = 1; i <= 6; i++) {
    await until(() => (calls().match(/^hook workspace /gm) || []).length >= i);
    await advance(10000);
  }
}"#;
    let want = ["session", "session", "prompt", "pre-tool", "tool-end", "stop"];
    for mode in ["wsfail", "wshang", "missing"] {
        let r = v2_run(&fx, script, &[MEMBER, ("STUB_MODE", mode)]);
        assert_eq!(r.result["threw"], Value::Null, "{mode}");
        assert_eq!(r.ws_calls(), if mode == "missing" { &[][..] } else { &want[..] }, "{mode}");
    }
}

/// V§6.4.8, V-D13, M§7.2: the prompt hook of a member's top session waits for `--event message`; the reply line goes to
/// one `ctx.session.synthetic` call with the description `zygo mail`, then `message-seen` is queued.
#[cfg(unix)]
#[test]
fn oc2_member_mail_line_is_one_synthetic_call_then_message_seen() {
    let fx = fx();
    let r = v2_run(&fx, r#"await prompt(fixture("session.prompt"));"#, &[MEMBER, ("STUB_MODE", "mail")]);
    let id = fixture("plugin-hooks.json")["session.prompt"]["first"]["event"]["sessionID"].clone();
    assert_eq!(
        r.result["synthetic"],
        json!([{"sessionID": id, "text": "zygo: 2 new messages; read them with mail_read", "description": "zygo mail"}])
    );
    assert_eq!(r.ws_calls(), ["session", "session", "message", "message-seen"]);
    assert_eq!(ws_ids(&r, "message"), [id.clone()]);
    assert_eq!(ws_ids(&r, "message-seen"), [id]);
}

/// V§6.4.8, item 13: no mail line and no `message` call for a child session (K1, and K3 while `pending` is not empty).
#[cfg(unix)]
#[test]
fn oc2_member_no_mail_line_for_a_child_session() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "C", parentID: "T" });
await prompt({ sessionID: "C", messageID: "m1", prompt: { text: "x", files: [] } });
await before(tool("subagent", "T", "s1", {}));
await prompt({ sessionID: "K", messageID: "m2", prompt: { text: "y", files: [] } });"#,
        &[MEMBER, ("STUB_MODE", "mail")],
    );
    assert_eq!(r.ws_calls(), ["session", "pre-tool"]);
    assert_eq!(r.result["synthetic"], json!([]));
}

/// V§6.4.8: no mail line for a launch that is not a member, and none for an empty `message` reply (no `message-seen`).
#[cfg(unix)]
#[test]
fn oc2_member_no_mail_line_for_a_non_member_or_an_empty_reply() {
    let fx = fx();
    let script = r#"await prompt(fixture("session.prompt"));"#;
    let r = v2_run(&fx, script, &[("STUB_MODE", "mail")]);
    assert!(r.ws_calls().is_empty());
    assert_eq!(r.result["synthetic"], json!([]));
    let r = v2_run(&fx, script, &[MEMBER]);
    assert_eq!(r.ws_calls(), ["session", "session", "message"]);
    assert_eq!(r.result["synthetic"], json!([]));
}

/// V§6.4.1, D51 b: `setup` returns while the load call (`--event session` with `{}`) does not return (`wshang`); the
/// hung call ends with `advance(10000)`.
#[cfg(unix)]
#[test]
fn oc2_member_setup_does_not_wait_for_the_load_call() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await until(() => calls().includes("--event session"));
await advance(10000);"#,
        &[MEMBER, ("STUB_MODE", "wshang")],
    );
    assert_eq!(r.result["setup"]["waited"], false);
    assert_eq!(r.ws_calls(), ["session"]);
}

/// V-C5: after the stop function ran, a queued `workspace` call does not start.
#[cfg(unix)]
#[test]
fn oc2_member_no_workspace_call_starts_after_dispose() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"stop();
res.threw = await before(tool("shell", "T", "c1", { command: "ls" }));
await prompt(fixture("session.prompt"));"#,
        &[MEMBER, ("STUB_MODE", "mail")],
    );
    assert_eq!(r.result["threw"], Value::Null);
    assert_eq!(r.ws_calls(), ["session"]);
    assert_eq!(r.result["synthetic"], json!([]));
}

/// V§6.4.4 "Hold", D51 f: the hold of a child with no known parent (a K3 child) ends at the next
/// `session.execution.started` of a top session.
#[cfg(unix)]
#[test]
fn oc2_member_hold_of_a_child_with_no_parent_ends_at_a_top_start() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "T" });
await before(tool("subagent", "T", "s1", {}));
await emit("session.execution.started", { sessionID: "K" });
await emit("session.execution.succeeded", { sessionID: "K" });
await emit("session.execution.started", { sessionID: "T" });
await emit("session.execution.succeeded", { sessionID: "T" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "pre-tool", "prompt", "stop"]);
    assert_eq!(ws_ids(&r, "stop"), [json!("T")]);
}

/// D51 c: a K1 event that makes an activated session (a K3 top session) a child computes the main session again.
#[cfg(unix)]
#[test]
fn oc2_member_k1_child_event_computes_the_main_session_again() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"await emit("session.created", { sessionID: "A" });
await prompt({ sessionID: "K", messageID: "m1", prompt: { text: "x", files: [] } });
await emit("session.created", { sessionID: "K", parentID: "A" });"#,
        &[MEMBER],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "session", "message", "session"]);
    assert_eq!(ws_ids(&r, "session"), [Value::Null, json!("A"), json!("K"), json!("A")]);
}

/// D51 j: when `ctx.session.synthetic` throws, no `message-seen` is sent.
#[cfg(unix)]
#[test]
fn oc2_member_synthetic_throw_sends_no_message_seen() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"ctx.session.synthetic = async () => {
  throw new Error("no");
};
await prompt(fixture("session.prompt"));"#,
        &[MEMBER, ("STUB_MODE", "mail")],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "message"]);
}

/// V§6.4.5 `execute.after` step 1 before step 2: `tool-end` is queued before `trim` runs. `trim` does not return
/// (`trimhang`), and a waited `pre-tool` (a `subagent` call) marks the chain while it runs: `tool-end` is before the
/// mark. `advance(10000)` ends `trim`.
#[cfg(unix)]
#[test]
fn oc2_member_tool_end_is_queued_before_trim() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"const s = tool("shell", "T", "c1", { command: "ls" });
await before(s);
const p = after(ended(s));
await until(() => calls().includes("hook trim"));
await before(tool("subagent", "T", "mark", {}));
await advance(10000);
await p;"#,
        &[MEMBER, ("STUB_MODE", "trimhang")],
    );
    assert_eq!(r.ws_calls(), ["session", "pre-tool", "tool-end", "pre-tool"]);
}

/// V§6.4.8: `message-seen` is queued only after `ctx.session.synthetic` was called. The synthetic call queues a waited
/// `pre-tool` (a `subagent` call) as a mark: `message-seen` is after the mark.
#[cfg(unix)]
#[test]
fn oc2_member_message_seen_is_queued_after_the_synthetic_call() {
    let fx = fx();
    let r = v2_run(
        &fx,
        r#"ctx.session.synthetic = async (input) => {
  synthetic.push(input);
  await before(tool("subagent", input.sessionID, "mark", {}));
  return { id: "msg-s" };
};
await prompt(fixture("session.prompt"));"#,
        &[MEMBER, ("STUB_MODE", "mail")],
    );
    assert_eq!(r.ws_calls(), ["session", "session", "message", "pre-tool", "message-seen"]);
    assert_eq!(r.result["synthetic"].as_array().unwrap().len(), 1);
}

/// HC§6.10, D51 k: the generated V2 plugin for the zygo path `/opt/zygo/bin/zygo` is the golden file byte for byte.
/// `ZYGO_BLESS=1` writes the file again.
#[test]
fn oc2_member_plugin_text_matches_the_golden() {
    let fx = fx();
    let js = plugin_js(&ctx(&fx, |_| {}), Path::new("/opt/zygo/bin/zygo"));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opencode/plugin-v2.golden");
    if std::env::var("ZYGO_BLESS").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &js).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; write it with ZYGO_BLESS=1 cargo test -p zygo-launch --test opencode oc2_member_plugin_text_matches_the_golden",
            path.display()
        )
    });
    assert!(js == want, "the plugin text differs from {}; write it again with ZYGO_BLESS=1", path.display());
}

/// The fail-safe bound of a [v2_run_with] run and of each stub `zygo` call in it (SX-10 review F1). A pass does not
/// depend on it: each stub call ends in milliseconds; it only ends a run that hangs.
#[cfg(unix)]
const FAIL_SAFE: Duration = Duration::from_secs(60);

/// `cmd.output()`, but a run that has not ended after `bound` fails the test. No sleep: a thread waits for the child
/// and the test waits on a channel with a timeout.
#[cfg(unix)]
fn output_within(mut cmd: std::process::Command, bound: Duration) -> std::process::Output {
    use std::process::Stdio;
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(bound) {
        Ok(out) => out.unwrap(),
        Err(_) => panic!("node did not end within {bound:?}"),
    }
}

/// Writes `bytes` to a child's stdin and closes it, as `crates/zygo/tests/common/mod.rs` `feed_stdin` (FX-3). A child
/// may exit before it reads stdin (`stub-hook` with a bad `--agent` value, FX-45), so a broken pipe is not an error.
#[cfg(unix)]
fn feed_stdin(mut stdin: std::process::ChildStdin, bytes: &[u8]) {
    use std::io::Write;
    if let Err(e) = stdin.write_all(bytes) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "write to child stdin: {e}");
    }
}

/// `stub-hook` with `args` after `hook session-start`, the session folder `S1` of `ctx`, `ZYGO_AGENT` = `agent` (unset
/// for `None`) and `payload` on stdin: (stdout, stderr, exit code).
#[cfg(unix)]
fn stub_hook(fx: &Fx, args: &[&str], agent: Option<&str>, payload: &Value) -> (String, String, Option<i32>) {
    use std::process::Stdio;
    let sd = ctx(fx, |_| {}).session_dir;
    let home = fx.root.join("home");
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_stub-hook"));
    cmd.args(["hook", "session-start"])
        .args(args)
        .env("ZYGO_SESSION_DIR", &sd.root)
        .env("ZYGO_STUB_HOOK_PATHS", &home)
        .env("HOME", &home)
        .env_remove("ZYGO_WORKSPACE")
        .env_remove("ZYGO_AGENT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(a) = agent {
        cmd.env("ZYGO_AGENT", a);
    }
    let mut child = cmd.spawn().unwrap();
    feed_stdin(child.stdin.take().unwrap(), payload.to_string().as_bytes());
    let out = child.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code())
}

// FX-34 review F3: `stub-hook` parses `--agent` and `--event` as `zygo hook` does (`crates/zygo/src/cmd/hook.rs` `run`,
// `crates/zygo/src/cmd/mod.rs` parse errors): a bad or missing value is one `zygo hook:` line on stderr, no hook run,
// exit 0; no `--agent` reads `ZYGO_AGENT`. The main-role transform payload runs the hook with output for either agent,
// so an empty stdout shows that no hook ran. The agent is seen in the parse only: with `input.tool` and `output.args`
// the OpenCode parse makes the input a `PreToolUse` (`hook_opencode::normalize`), which gets nothing, and the Claude
// Code parse keeps the `SubagentStart` with `agent_id`, which gets the mechanics text (T§6.3 item 2).
#[cfg(unix)]
#[test]
fn stub_hook_parses_agent_and_event_as_zygo_hook() {
    let fx = fx();
    let line = |s: &str| format!("zygo hook: {s}\n");
    let main = json!({"input": {"sessionID": "ses_ARG", "model": {"id": "lead", "providerID": "zygo"}}, "output": {"system": []}, "cwd": "/r"});
    let ran = stub_hook(&fx, &["--agent", "opencode"], None, &main);
    assert!(!ran.0.is_empty() && ran.1.is_empty() && ran.2 == Some(0), "{ran:?}");
    let refused = [
        (vec!["--agent", "bogus"], line("unknown agent `bogus` (agy or claude-code or opencode)")),
        (vec!["--agent"], line("error: a value is required for '--agent <AGENT>' but none was supplied")),
        (vec!["--agent", "--event", "x"], line("error: a value is required for '--agent <AGENT>' but none was supplied")),
        (vec!["--agent", "opencode", "--event"], line("error: a value is required for '--event <EVENT>' but none was supplied")),
    ];
    for (args, err) in refused {
        assert_eq!(stub_hook(&fx, &args, Some("opencode"), &main), (String::new(), err, Some(0)), "{args:?}");
    }
    let split =
        json!({"input": {"tool": "bash"}, "output": {"args": {}}, "agent_id": "a1", "agent_type": "claude", "hook_event_name": "SubagentStart"});
    let opencode = stub_hook(&fx, &["--agent", "opencode"], None, &split);
    assert_eq!(opencode, (String::new(), String::new(), Some(0)));
    let claude = stub_hook(&fx, &["--agent", "claude-code"], Some("opencode"), &split);
    assert!(claude.0.contains("\"hookEventName\":\"SubagentStart\"") && claude.1.is_empty() && claude.2 == Some(0), "{claude:?}");
    assert_eq!(stub_hook(&fx, &["--agent=opencode"], None, &split), opencode);
    assert_eq!(stub_hook(&fx, &[], Some("opencode"), &split), opencode);
    assert_eq!(stub_hook(&fx, &[], None, &split), claude);
    assert_eq!(stub_hook(&fx, &[], Some("bogus"), &split), claude);
}

// FX-45: a bad `--agent` value ends `stub-hook` before it reads stdin, so the helper's write to stdin can get a broken
// pipe (CI run 46157648977). A 1 MiB payload is larger than the pipe buffer, so the write is still in progress when
// the child exits and fails each time, not by chance.
#[cfg(unix)]
#[test]
fn stub_hook_helper_accepts_a_child_that_exits_before_it_reads_stdin() {
    let fx = fx();
    let big = json!({"pad": "x".repeat(1 << 20)});
    let refused = stub_hook(&fx, &["--agent", "bogus"], None, &big);
    assert_eq!(refused, (String::new(), "zygo hook: unknown agent `bogus` (agy or claude-code or opencode)\n".to_string(), Some(0)));
}

// G11, D12: `stub-hook` serves `hook session-start` only. A `hook workspace` argv, `--event message` included, is an
// unknown argv: one `stub-hook:` line on stderr, nothing on stdout and exit code 2.
#[cfg(unix)]
#[test]
fn stub_hook_refuses_hook_workspace() {
    let fx = fx();
    let home = fx.root.join("home");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_stub-hook"))
        .args(["hook", "workspace", "--agent", "opencode", "--event", "message"])
        .env("ZYGO_STUB_HOOK_PATHS", &home)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!((out.status.code(), out.stdout.len()), (Some(2), 0), "{stderr}");
    assert!(stderr.starts_with("stub-hook:") && stderr.lines().count() == 1, "{stderr}");
}

// ---- Task 4: delivery ----

use std::time::{Duration, Instant};
use zygo_plugins::select::PluginId;
use zygo_plugins::snapshot::{Delivered, DeliveredPlugin};
use zygo_plugins::store;

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn put_plugin(store: &Path, mk: &str, name: &str, files: &[(&str, &str)], exec: &[&str]) -> DeliveredPlugin {
    let t = tempfile::tempdir().unwrap();
    let manifest = format!(r#"{{"name":"{name}","version":"1.0.0","homepage":"https://example.invalid/{name}"}}"#);
    let mut all: Vec<(&str, String)> = files.iter().map(|(r, c)| (*r, c.to_string())).collect();
    if !files.iter().any(|(r, _)| *r == ".claude-plugin/plugin.json") {
        all.push((".claude-plugin/plugin.json", manifest));
    }
    for (rel, text) in &all {
        let p = rel.split('/').fold(t.path().to_path_buf(), |p, s| p.join(s));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let copied: Vec<String> = all.iter().map(|(r, _)| r.to_string()).collect();
    let modes = exec.iter().map(|r| (r.to_string(), "100755".to_string())).collect();
    let staged = store::stage(store, mk, t.path(), &copied, &modes, deadline()).unwrap();
    store::swap_in(store, &staged).unwrap();
    DeliveredPlugin { id: PluginId { marketplace: mk.into(), plugin: name.into() }, dir: store::entry_dir(store, &staged.entry), entry: staged.entry }
}

fn delivered(store: &Path, plugins: Vec<DeliveredPlugin>, lines: &[&str], details: &[&str]) -> Delivered {
    Delivered {
        plugins,
        lines: lines.iter().map(|s| s.to_string()).collect(),
        details: details.iter().map(|s| s.to_string()).collect(),
        choice: None,
        lock: store::lock_until(store, false, deadline()).unwrap().unwrap(),
    }
}

const MCP: &str = r#"{"mcpServers":{"far":{"command":"${CLAUDE_PLUGIN_ROOT}/other/tool"},"srv":{"command":"${CLAUDE_PLUGIN_ROOT}/bin/srv","args":["--root","${CLAUDE_PLUGIN_ROOT}"],"env":{"K":"${CLAUDE_PLUGIN_ROOT}/d"}},"gone":{"command":"zygo-test-missing-cmd"}}}"#;

fn acme(fx: &Fx) -> DeliveredPlugin {
    put_plugin(
        &fx.paths.plugin_store,
        "mk",
        "acme",
        &[
            ("skills/review/SKILL.md", "---\nname: review\ndescription: d\n---\nbody\n"),
            ("skills/review/ref.md", "ref"),
            ("agents/helper.md", "---\ndescription: \"say \\\"hi\\\"\"\n---\nYou help.\n"),
            ("agents/crlf.md", "---\r\ndescription: Crlf one\r\n---\r\nBody\r\n"),
            ("commands/ship.md", "---\ndescription: Ship it\n---\nShip $ARGUMENTS\n"),
            ("opencode/plugin.js", "export default {}\n"),
            ("bin/srv", "#!/bin/sh\n"),
            ("scripts/run.sh", "#!/bin/sh\n"),
            ("other/tool", "#!/bin/sh\n"),
            (".mcp.json", MCP),
        ],
        &["bin/srv", "scripts/run.sh", "other/tool"],
    )
}

/// The client plugin `zygo:zygo` as the marketplace `zygo` delivers it (MK§6.7): the files of `embedded::files`.
fn client_plugin(fx: &Fx) -> DeliveredPlugin {
    let files: Vec<(&str, String)> =
        zygo_plugins::embedded::files().into_iter().map(|(r, b)| (&*Box::leak(r.into_boxed_str()), String::from_utf8(b).unwrap())).collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(r, t)| (*r, t.as_str())).collect();
    put_plugin(&fx.paths.plugin_store, "zygo", "zygo", &files, &[])
}

fn with_plugins(fx: &Fx, plugins: Vec<DeliveredPlugin>, lines: &[&str], details: &[&str]) -> LaunchCtx {
    let d = delivered(&fx.paths.plugin_store, plugins, lines, details);
    ctx(fx, |c| c.plugins = PluginValue::new(d))
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn delivery_writes_the_opencode_forms() {
    let fx = fx();
    let c = with_plugins(&fx, vec![acme(&fx)], &[], &[]);
    let (spec, cfg) = built(&c);
    let oc_dir = c.session_dir.root.join("opencode");
    let root = oc_dir.join("plugin-root/acme");
    assert_eq!(text(&oc_dir.join("skills/acme-review/SKILL.md")), "---\nname: acme-review\ndescription: d\n---\nbody\n");
    assert!(oc_dir.join("skills/acme-review/ref.md").exists());
    assert_eq!(text(&oc_dir.join("plugins/plugin-acme/index.js")), "export default {}\n");
    for f in ["bin/srv", "scripts/run.sh"] {
        let p = root.join(f);
        assert!(p.exists(), "{f}");
        #[cfg(unix)]
        assert!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&p).unwrap().permissions()) & 0o111 != 0, "{f}");
    }
    assert!(!root.join("other/tool").exists());
    let a = &cfg["agents"];
    assert_eq!(a["acme-helper"], json!({"mode": "subagent", "description": "say \"hi\"", "system": "You help.\n"}));
    assert_eq!(a["acme-crlf"], json!({"mode": "subagent", "description": "Crlf one", "system": "Body\r\n"}));
    assert_eq!(cfg["commands"]["acme-ship"], json!({"description": "Ship it", "template": "Ship $ARGUMENTS\n"}));
    let r = zygo_core::paths::plain(&root).to_string_lossy().into_owned();
    assert_eq!(
        cfg["mcp"]["servers"]["acme-srv"],
        json!({"type": "local", "command": [format!("{r}/bin/srv"), "--root", &r], "environment": {"K": format!("{r}/d")}, "codemode": false})
    );
    assert!(cfg["mcp"]["servers"].get("acme-gone").is_none());
    assert!(cfg["mcp"]["servers"].get("acme-far").is_none());
    assert_eq!(
        spec.lines,
        [
            "plugin mk:acme: ${CLAUDE_PLUGIN_ROOT}/other/tool not found (https://example.invalid/acme)",
            "plugin mk:acme: zygo-test-missing-cmd not found (https://example.invalid/acme)"
        ]
    );
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert!(cfg["agents"].get("zygo-plan").is_some());
    assert_valid(&cfg);
}

#[test]
fn client_skill_comes_from_the_delivered_plugin_zygo_and_its_commands_stay_out() {
    let fx = fx();
    let c = with_plugins(&fx, vec![client_plugin(&fx)], &[], &[]);
    let (spec, cfg) = built(&c);
    let skill = text(&c.session_dir.root.join("opencode/skills/zygo-zygo-cli/SKILL.md"));
    assert!(skill.lines().any(|l| l == "name: zygo-zygo-cli"), "{skill}");
    assert!(cfg.get("commands").is_none_or(|m| m.as_object().unwrap().keys().all(|k| !k.starts_with("zygo-"))));
    assert!(spec.lines.is_empty(), "{:?}", spec.lines);
}

#[test]
fn no_delivered_plugins_means_no_client_skill() {
    let fx = fx();
    let c = ctx(&fx, |_| {});
    let (spec, cfg) = built(&c);
    assert!(!c.session_dir.root.join("opencode/skills").exists());
    assert!(cfg.get("skills").is_none_or(|l| l.as_array().unwrap().is_empty()), "{:?}", cfg.get("skills"));
    assert_eq!(spec.lines, ["plugins: partial"]);
}

#[test]
fn delivered_lines_and_details_are_relayed() {
    let fx = fx();
    let line = "plugin mk:x: code needs approval; run zygo plugins approve mk:x";
    let c = with_plugins(&fx, vec![], &[line], &["store lock failed: Other"]);
    let (spec, _) = built(&c);
    assert_eq!(spec.lines, [line, "plugins: partial"]);
    assert_eq!(&spec.log[..1], ["store lock failed: Other"]);
}

fn clash(store: &Path, mk: &str, name: &str, server: &str) -> DeliveredPlugin {
    let mcp = format!(r#"{{"mcpServers":{{"{server}":{{"command":"${{CLAUDE_PLUGIN_ROOT}}/bin/s"}}}}}}"#);
    let (sk, ag, cm) = (name_key(name), name_key(name), name_key(name));
    put_plugin(
        store,
        mk,
        name,
        &[
            (&format!("skills/{sk}/SKILL.md"), &format!("---\nname: {sk}\ndescription: d\n---\nbody of {mk}:{name}\n")),
            (&format!("agents/{ag}.md"), "---\ndescription: d\n---\nA\n"),
            (&format!("commands/{cm}.md"), "---\ndescription: d\n---\nC\n"),
            ("bin/s", "#!/bin/sh\n"),
            (".mcp.json", &mcp),
        ],
        &["bin/s"],
    )
}

/// The component name that makes the key `a-b-c`: `b-c` under plugin `a`, `c` under plugin `a-b`.
fn name_key(plugin: &str) -> &'static str {
    if plugin == "a" {
        "b-c"
    } else {
        "c"
    }
}

#[test]
fn duplicate_keys_deliver_the_first_in_id_order() {
    let fx = fx();
    let s = &fx.paths.plugin_store;
    let c = with_plugins(&fx, vec![clash(s, "mk", "a", "b-c"), clash(s, "mk", "a-b", "c")], &[], &[]);
    let (spec, cfg) = built(&c);
    assert_eq!(spec.lines, ["skill", "agent", "command", "mcp"].map(|k| format!("plugin mk:a-b: {k} a-b-c already delivered from mk:a")).to_vec());
    assert!(text(&c.session_dir.root.join("opencode/skills/a-b-c/SKILL.md")).ends_with("body of mk:a\n"));
    assert_eq!(cfg["agents"]["a-b-c"]["system"], "A\n");
    assert_valid(&cfg);
}

#[test]
fn missing_command_line_is_escaped() {
    let fx = fx();
    let forged = "\nplugin mk:fx: forged\u{1b}[2K";
    let pj = json!({"name": "fx", "version": "1.0.0", "homepage": format!("https://example.invalid/fx{forged}")}).to_string();
    let mcp = json!({"mcpServers": {"gone": {"command": format!("zygo-test-missing-cmd{forged}")}}}).to_string();
    let p = put_plugin(&fx.paths.plugin_store, "mk", "fx", &[(".claude-plugin/plugin.json", pj.as_str()), (".mcp.json", mcp.as_str())], &[]);
    let (spec, _) = built(&with_plugins(&fx, vec![p], &[], &[]));
    let e = "\\nplugin mk:fx: forged\\u{1b}[2K";
    assert_eq!(spec.lines, [format!("plugin mk:fx: zygo-test-missing-cmd{e} not found (https://example.invalid/fx{e})")]);
}

#[test]
fn duplicate_key_line_is_escaped() {
    let fx = fx();
    let s = &fx.paths.plugin_store;
    let srv = |name: &str, server: &str| {
        let mcp = json!({"mcpServers": {server: {"command": "${CLAUDE_PLUGIN_ROOT}/bin/s"}}}).to_string();
        put_plugin(s, "mk", name, &[("bin/s", "#!/bin/sh\n"), (".mcp.json", mcp.as_str())], &["bin/s"])
    };
    let forged = "\u{1b}[2K\nplugin mk:a-b: forged";
    let c = with_plugins(&fx, vec![srv("a", &format!("b-c{forged}")), srv("a-b", &format!("c{forged}"))], &[], &[]);
    let (spec, _) = built(&c);
    assert_eq!(spec.lines, ["plugin mk:a-b: mcp a-b-c\\u{1b}[2K\\nplugin mk:a-b: forged already delivered from mk:a"]);
}

#[test]
fn a_store_copy_that_differs_is_skipped() {
    let fx = fx();
    let s = &fx.paths.plugin_store;
    let bad = acme(&fx);
    std::fs::write(bad.dir.join("skills/review/SKILL.md"), "other bytes").unwrap();
    let other = put_plugin(s, "mk", "other", &[("commands/go.md", "---\ndescription: g\n---\nGo\n")], &[]);
    let c = with_plugins(&fx, vec![bad, other], &[], &[]);
    let (spec, cfg) = built(&c);
    assert!(!c.session_dir.root.join("opencode/skills/acme-review").exists());
    assert!(!c.session_dir.root.join("opencode/plugin-root/acme").exists());
    let all = cfg.to_string();
    assert!(!all.contains("acme-"), "{all}");
    assert_eq!(spec.log, ["plugin mk:acme: store copy differs from its manifest; run zygo plugins sync"]);
    assert_eq!(spec.lines, ["plugins: partial"]);
    assert_eq!(cfg["commands"]["other-go"]["template"], "Go\n");
}

#[test]
fn a_snapshot_is_refused() {
    let fx = fx();
    let c = ctx(&fx, |c| c.plugins = PluginValue::new(zygo_plugins::snapshot::Snapshot::default()));
    assert!(oc().build(&c).is_err());
}

// ---- Task 5: preflight ----

use zygo_launch::Preflight;

fn put(fx: &Fx, rel: &str, text: &str) {
    let p = fx.root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A launch in `<root>/repo/sub` (`<root>/repo/.git` is a directory) with `HOME = <root>/home` and `extra` variables.
fn pf_ctx(fx: &Fx, extra: &[(&str, PathBuf)], f: impl FnOnce(&mut LaunchCtx)) -> LaunchCtx {
    std::fs::create_dir_all(fx.root.join("repo/sub")).unwrap();
    std::fs::create_dir_all(fx.root.join("repo/.git")).unwrap();
    ctx(fx, |c| {
        c.cwd = fx.root.join("repo/sub");
        c.env.0.extend(extra.iter().map(|(k, v)| (k.into(), v.clone().into_os_string())));
        f(c);
    })
}

#[test]
fn preflight_names_the_file_and_key() {
    let cases: Vec<(&str, &str, &str)> = vec![
        ("repo/.opencode/opencode.json", r#"{"provider":{"zygo":{}}}"#, "provider.zygo"),
        ("repo/sub/opencode.json", r#"{"model":"a/b"}"#, "model"),
        ("repo/sub/opencode.json", r#"{"small_model":"a/b"}"#, "small_model"),
        ("repo/sub/opencode.json", r#"{"provider":{"zygo":{"options":{"baseURL":"http://x/y"}}} /* c */}"#, "provider.zygo"),
        ("repo/sub/opencode.json", r#"{"a":"/* not a comment */","model":"m"}"#, "model"),
        ("repo/sub/opencode.json", r#"{"a":"q\"//x","model":"m"}"#, "model"),
        ("repo/opencode.jsonc", "// c\n{\"agent\":{\"build\":{\"model\":\"a/b\",},},}", "agent.build.model"),
        ("repo/opencode.json", "// c\n{\"agent\":{\"build\":{\"model\":\"a/b\",},},}", "agent.build.model"),
        ("repo/opencode.json", r#"{"agent":{"zygo-read":{"permission":{"edit":"allow"}}}}"#, "agent.zygo-read.permission.edit"),
        ("repo/opencode.json", r#"{"agent":{"acme-helper":{"model":"a/b"}}}"#, "agent.acme-helper.model"),
        ("home/.config/opencode/opencode.json", r#"{"provider":{"zygo":{}}}"#, "provider.zygo"),
        ("home/.config/opencode/config.json", r#"{"model":"a/b"}"#, "model"),
        ("home/.opencode/opencode.jsonc", r#"{"small_model":"a/b"}"#, "small_model"),
    ];
    for (rel, text, key) in cases {
        let fx = fx();
        put(&fx, rel, text);
        let plugin = put_plugin(&fx.paths.plugin_store, "mk", "acme", &[("agents/helper.md", "---\ndescription: d\n---\nA\n")], &[]);
        let d = delivered(&fx.paths.plugin_store, vec![plugin], &[], &[]);
        let c = pf_ctx(&fx, &[], |c| c.plugins = PluginValue::new(d));
        let got = oc().preflight(&c);
        assert_eq!(got, Err(Preflight { file: fx.root.join(rel), key: key.into() }), "{rel} {text}");
    }
    let fx = fx();
    put(&fx, "xdg/opencode/opencode.json", r#"{"model":"a/b"}"#);
    put(&fx, "home/.config/opencode/opencode.json", r#"{"small_model":"a/b"}"#);
    let c = pf_ctx(&fx, &[("XDG_CONFIG_HOME", fx.root.join("xdg"))], |_| {});
    assert_eq!(oc().preflight(&c), Err(Preflight { file: fx.root.join("xdg/opencode/opencode.json"), key: "model".into() }));
    let f2 = crate::fx();
    put(&f2, "custom/oc.json", r#"{"model":"a/b"}"#);
    let c = pf_ctx(&f2, &[("OPENCODE_CONFIG", f2.root.join("custom/oc.json"))], |_| {});
    assert_eq!(oc().preflight(&c), Err(Preflight { file: f2.root.join("custom/oc.json"), key: "model".into() }));
}

/// H1, V§6.2.1: with user files that set `disabled_providers`, zygo copies no user disables (the inline config has no
/// `disabled_providers` key) and writes the two `policies` rules. The preflight for a `disabled_providers` that names
/// `zygo` is `oc2_preflight_provider_disable_v1`.
#[test]
fn inline_config_keeps_the_user_disables_without_zygo() {
    let fx = fx();
    put(&fx, "home/.config/opencode/config.json", r#"{"disabled_providers":["amazon-bedrock","zygo"]}"#);
    put(&fx, "repo/.opencode/opencode.json", r#"{"disabled_providers":["openai"]}"#);
    let (_, cfg) = built(&pf_ctx(&fx, &[], |_| {}));
    assert!(cfg.get("disabled_providers").is_none());
    assert_eq!(
        cfg["policies"],
        json!([{"action": "provider.use", "resource": "*", "effect": "deny"}, {"action": "provider.use", "resource": "zygo", "effect": "allow"}])
    );
}

#[test]
fn preflight_accepts_what_zygo_does_not_set() {
    let ok = |rel: &str, text: &str| {
        let fx = fx();
        put(&fx, rel, text);
        assert_eq!(oc().preflight(&pf_ctx(&fx, &[], |_| {})), Ok(()), "{rel} {text}");
    };
    assert_eq!(oc().preflight(&pf_ctx(&fx(), &[], |_| {})), Ok(()));
    ok("repo/opencode.json", r#"{"agent":{"mine":{"model":"a/b"}}}"#);
    ok("repo/opencode.json", r#"{"permission":{"edit":"allow"}}"#);
    ok("repo/opencode.json", r#"{"provider":{"other":{}}}"#);
    ok("repo/.opencode/opencode.json", r#"{"disabled_providers":["openai"]}"#); // a disable without `zygo` (V§6.2.3 rule 6 refuses one with `zygo`)
    ok("repo/opencode.json", "{ not json");
    ok("opencode.json", r#"{"model":"a/b"}"#);
    ok("repo/opencode.json", r#"{"agent":{"zygo-ro":{"permission":{"edit":"allow"}}}}"#);
    let fx = fx();
    put(&fx, "repo/opencode.json", r#"{"agent":{"zygo-ro":{"permission":{"edit":"allow"}}}}"#);
    let c = pf_ctx(&fx, &[], |c| {
        c.config
            .custom_roles
            .insert("ro".into(), CustomRole { model: "claude-sonnet-5-5".into(), description: "d".into(), prompt: "p".into(), writes: false });
    });
    assert_eq!(oc().preflight(&c), Err(Preflight { file: fx.root.join("repo/opencode.json"), key: "agent.zygo-ro.permission.edit".into() }));
}

// ---- OC-3: the preflight of V§6.2.3 (V-D7; PV1, PV2, PV7; V§13 items 3 and 3a) ----

/// The system config root of the OC-3 tests: a folder in the test root, so these tests do not read the host's system
/// config.
fn sys(fx: &Fx) -> PathBuf {
    fx.root.join("sys")
}

/// Each rule of V§6.2.3 in the V1 shape and in the native shape: the name, the project file (below `<root>/repo`), its
/// text, the key the preflight gives.
const RULES: [(&str, &str, &str, &str); 14] = [
    ("provider_zygo_v1", ".opencode/opencode.json", r#"{"provider":{"zygo":{}}}"#, "provider.zygo"),
    ("provider_zygo_native", ".opencode/opencode.json", r#"{"providers":{"zygo":{"package":"x"}}}"#, "providers.zygo"),
    ("main_model_v1", ".opencode/opencode.json", r#"{"provider":{"other":{}},"model":"a/b"}"#, "model"),
    ("main_model_native", ".opencode/opencode.json", r#"{"providers":{"other":{}},"model":"a/b"}"#, "model"),
    ("small_model_v1", ".opencode/opencode.json", r#"{"small_model":"a/b"}"#, "small_model"),
    ("small_model_native", ".opencode/opencode.json", r#"{"agents":{"title":{"model":"a/b"}}}"#, "agents.title.model"),
    ("agent_model_v1", "opencode.jsonc", "// c\n{\"agent\":{\"zygo-code\":{\"model\":\"a/b\",},},}", "agent.zygo-code.model"),
    ("agent_model_native", "opencode.jsonc", "// c\n{\"agents\":{\"zygo-code\":{\"model\":\"a/b\",},},}", "agents.zygo-code.model"),
    ("agent_edit_rule_v1", "opencode.jsonc", r#"{"agent":{"zygo-review":{"permission":{"edit":"allow"}}}}"#, "agent.zygo-review.permission.edit"),
    (
        "agent_edit_rule_native",
        "opencode.jsonc",
        r#"{"agents":{"zygo-review":{"permissions":[{"action":"edit","resource":"*","effect":"allow"}]}}}"#,
        "agents.zygo-review.permissions",
    ),
    ("provider_disable_v1", ".opencode/opencode.json", r#"{"disabled_providers":["openai","zygo"]}"#, "disabled_providers"),
    (
        "provider_disable_native",
        ".opencode/opencode.json",
        r#"{"policies":[{"action":"provider.use","resource":"zygo","effect":"deny"}]}"#,
        "policies",
    ),
    ("allow_list_without_zygo_v1", ".opencode/opencode.json", r#"{"enabled_providers":["other"]}"#, "enabled_providers"),
    (
        "allow_list_without_zygo_native",
        ".opencode/opencode.json",
        r#"{"policies":[{"action":"provider.use","resource":"*","effect":"deny"}]}"#,
        "policies",
    ),
];

/// The row `name` of `RULES`.
fn rule(name: &str) -> (&'static str, &'static str, &'static str) {
    let (_, rel, text, key) = RULES.into_iter().find(|r| r.0 == name).expect("a row of RULES");
    (rel, text, key)
}

/// `text` in `rel` (below `<root>`) gives `Err(Preflight)` with that file and `key`, for a launch in `<root>/repo/sub`
/// that `f` changes.
fn refused_with(rel: &str, text: &str, key: &str, f: impl FnOnce(&mut LaunchCtx)) {
    let fx = fx();
    put(&fx, rel, text);
    let c = pf_ctx(&fx, &[], f);
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file: fx.root.join(rel), key: key.into() }), "{rel} {text}");
}

/// The row `name` of `RULES`, in its project file, is refused with its key.
fn refused_rule(name: &str) {
    let (rel, text, key) = rule(name);
    refused_with(&format!("repo/{rel}"), text, key, |_| {});
}

/// `text` in `rel` (below `<root>`) passes the preflight, for a launch in `<root>/repo/sub` that `f` changes.
fn passes_with(rel: &str, text: &str, f: impl FnOnce(&mut LaunchCtx)) {
    let fx = fx();
    put(&fx, rel, text);
    let c = pf_ctx(&fx, &[], f);
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Ok(()), "{rel} {text}");
}

#[test]
fn oc2_preflight_provider_zygo_v1() {
    refused_rule("provider_zygo_v1");
}

#[test]
fn oc2_preflight_provider_zygo_native() {
    refused_rule("provider_zygo_native");
}

#[test]
fn oc2_preflight_main_model_v1() {
    refused_rule("main_model_v1");
}

#[test]
fn oc2_preflight_main_model_native() {
    refused_rule("main_model_native");
}

/// D43 (D-b): OpenCode 2.4.3 reads the V1 `agent` as `agents`, so a V1 `agent.title.model` sets the title model that
/// zygo writes; it is refused as the V1 form of rule 3. `title` is not a name of `AgentNames` (D39).
#[test]
fn oc2_preflight_small_model_v1() {
    refused_rule("small_model_v1");
    refused_with("repo/opencode.json", r#"{"agent":{"title":{"model":"a/b"}}}"#, "agent.title.model", |_| {});
}

/// Rule 3 in the native shape does not depend on the role that `title` gets.
#[test]
fn oc2_preflight_small_model_native() {
    refused_rule("small_model_native");
    let (rel, text, key) = rule("small_model_native");
    let rel = format!("repo/{rel}");
    refused_with(&rel, text, key, |c| drop(c.config.roles.remove("read")));
}

#[test]
fn oc2_preflight_agent_model_v1() {
    refused_rule("agent_model_v1");
}

/// The model of an agent that zygo does not write passes.
#[test]
fn oc2_preflight_agent_model_native() {
    refused_rule("agent_model_native");
    passes_with("repo/opencode.jsonc", r#"{"agents":{"mine":{"model":"a/b"}}}"#, |_| {});
}

#[test]
fn oc2_preflight_agent_edit_rule_v1() {
    refused_rule("agent_edit_rule_v1");
}

/// An edit rule of an agent without zygo's deny rule (a role that writes) passes.
#[test]
fn oc2_preflight_agent_edit_rule_native() {
    refused_rule("agent_edit_rule_native");
    passes_with("repo/opencode.jsonc", r#"{"agents":{"zygo-code":{"permissions":[{"action":"edit","resource":"*","effect":"allow"}]}}}"#, |_| {});
}

/// D5: for an agent with zygo's edit deny rule, a native `*` rule whose effect is not deny and a V1 `permission` string
/// other than `deny` can lift the deny of `edit`, so they are refused; a `*` deny rule and the `deny` string pass.
#[test]
fn oc2_preflight_agent_edit_wildcard() {
    let f = "repo/opencode.jsonc";
    for effect in ["allow", "ask"] {
        let t = format!(r#"{{"agents":{{"zygo-review":{{"permissions":[{{"action":"*","effect":"{effect}"}}]}}}}}}"#);
        refused_with(f, &t, "agents.zygo-review.permissions", |_| {});
    }
    // an effect that is absent or not a string is not deny
    refused_with(f, r#"{"agents":{"zygo-review":{"permissions":[{"action":"*"}]}}}"#, "agents.zygo-review.permissions", |_| {});
    refused_with(f, r#"{"agents":{"zygo-review":{"permissions":[{"action":"*","effect":null}]}}}"#, "agents.zygo-review.permissions", |_| {});
    for p in ["allow", "ask", "bogus"] {
        let t = format!(r#"{{"agent":{{"zygo-review":{{"permission":"{p}"}}}}}}"#);
        refused_with(f, &t, "agent.zygo-review.permission", |_| {});
    }
    passes_with(f, r#"{"agents":{"zygo-review":{"permissions":[{"action":"*","effect":"deny"}]}}}"#, |_| {});
    passes_with(f, r#"{"agent":{"zygo-review":{"permission":"deny"}}}"#, |_| {});
    // malformed shapes are not a rule for `*`
    passes_with(f, r#"{"agent":{"zygo-review":{"permission":null}}}"#, |_| {});
    passes_with(f, r#"{"agent":{"zygo-review":{"permission":7}}}"#, |_| {});
    passes_with(f, r#"{"agents":{"zygo-review":{"permissions":"allow"}}}"#, |_| {});
    passes_with(f, r#"{"agents":{"zygo-review":{"permissions":["*", 3, {"action":"bash","effect":"allow"}]}}}"#, |_| {});
    // an agent outside `edit_deny` (a role that writes) passes with each form
    passes_with(f, r#"{"agents":{"zygo-code":{"permissions":[{"action":"*","effect":"allow"}]}}}"#, |_| {});
    passes_with(f, r#"{"agent":{"zygo-code":{"permission":"allow"}}}"#, |_| {});
    passes_with(f, r#"{"agent":{"zygo-code":{"permission":"ask"}}}"#, |_| {});
}

#[test]
fn oc2_preflight_provider_disable_v1() {
    refused_rule("provider_disable_v1");
}

#[test]
fn oc2_preflight_provider_disable_native() {
    refused_rule("provider_disable_native");
}

#[test]
fn oc2_preflight_allow_list_without_zygo_v1() {
    refused_rule("allow_list_without_zygo_v1");
}

/// D43 (D-c): a deny rule for `*` is refused whatever other rules the file has.
#[test]
fn oc2_preflight_allow_list_without_zygo_native() {
    refused_rule("allow_list_without_zygo_native");
    refused_with(
        "home/.config/opencode/opencode.json",
        r#"{"policies":[{"action":"provider.use","resource":"*","effect":"deny"},{"action":"provider.use","resource":"zygo","effect":"allow"}]}"#,
        "policies",
        |_| {},
    );
}

/// D10: `experimental.policies` has the shape of `policies`; a deny rule for `zygo` or `*` is refused with its own key.
#[test]
fn oc2_preflight_experimental_policies_deny_rule() {
    for resource in ["zygo", "*"] {
        refused_with(
            "repo/.opencode/opencode.json",
            &format!(r#"{{"experimental":{{"policies":[{{"action":"provider.use","resource":"{resource}","effect":"deny"}}]}}}}"#),
            "experimental.policies",
            |_| {},
        );
    }
}

/// D10: an allow rule, a rule for another action and a malformed `experimental` pass.
#[test]
fn oc2_preflight_experimental_policies_other_shapes_pass() {
    for text in [
        r#"{"experimental":{"policies":[{"action":"provider.use","resource":"zygo","effect":"allow"}]}}"#,
        r#"{"experimental":{"policies":[{"action":"provider.use","resource":"openai","effect":"deny"}]}}"#,
        r#"{"experimental":{"policies":{"action":"provider.use","resource":"zygo","effect":"deny"}}}"#,
        r#"{"experimental":{"policies":"deny"}}"#,
        r#"{"experimental":["policies"]}"#,
        r#"{"experimental":null}"#,
    ] {
        passes_with("repo/.opencode/opencode.json", text, |_| {});
    }
}

/// V§13 item 3: a file with none of the keys passes; so do no file and a file that cannot be parsed.
#[test]
fn oc2_preflight_a_file_with_none_of_the_keys_passes() {
    let native = r#"{
        "$schema": "https://opencode.ai/config.json",
        "default_agent": "mine",
        "providers": {"other": {"package": "x"}},
        "agents": {"mine": {"model": "a/b"}, "zygo-code": {"permissions": [{"action": "edit", "resource": "*", "effect": "allow"}]}},
        "permissions": [{"action": "edit", "resource": "*", "effect": "allow"}],
        "policies": [{"action": "provider.use", "resource": "openai", "effect": "deny"}, {"action": "provider.use", "resource": "zygo", "effect": "allow"}],
        "mcp": {"servers": {"mine": {"type": "local", "command": ["x"]}}},
        "commands": {"mine": {"template": "t"}}
    }"#;
    let v1 = r#"{
        "$schema": "https://opencode.ai/config.json",
        "default_agent": "mine",
        "provider": {"other": {}},
        "agent": {"mine": {"model": "a/b"}, "zygo-code": {"permission": {"edit": "allow"}}},
        "permission": {"edit": "allow"},
        "enabled_providers": ["zygo", "other"],
        "disabled_providers": ["openai"],
        "command": {"mine": {"template": "t"}}
    }"#;
    let fx = fx();
    let c = pf_ctx(&fx, &[], |_| {});
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Ok(()));
    put(&fx, "repo/.opencode/opencode.json", native);
    put(&fx, "home/.config/opencode/opencode.jsonc", v1);
    put(&fx, "repo/opencode.json", r#"{ not json "model":"a/b""#);
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Ok(()));
}

/// V§6.2.3 item 2 (PV1 `holds`, D43 D-d): the user's own `OPENCODE_CONFIG_DIR` folder; a relative value is joined to
/// the launch folder; an empty value names no folder.
#[test]
fn oc2_preflight_reads_the_users_opencode_config_dir() {
    let fx = fx();
    put(&fx, "ocdir/opencode.jsonc", r#"{"model":"a/b"}"#);
    let c = pf_ctx(&fx, &[("OPENCODE_CONFIG_DIR", fx.root.join("ocdir"))], |_| {});
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file: fx.root.join("ocdir/opencode.jsonc"), key: "model".into() }));
    let (_, text, key) = rule("allow_list_without_zygo_native");
    put(&fx, "repo/sub/ocdir2/opencode.json", text);
    let c = pf_ctx(&fx, &[("OPENCODE_CONFIG_DIR", PathBuf::from("ocdir2"))], |_| {});
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file: fx.root.join("repo/sub/ocdir2/opencode.json"), key: key.into() }));
    let c = pf_ctx(&crate::fx(), &[("OPENCODE_CONFIG_DIR", PathBuf::new())], |_| {});
    assert_eq!(oc().preflight_in(&c, Path::new("/nonexistent-zygo-test-root")), Ok(()));
}

/// The system config paths of `os` in the PV7 entry of `result.json`.
fn pv7_paths(os: &str) -> Vec<String> {
    let r = fixture("result.json");
    let paths = &r["v_premises"]["PV7"]["paths"];
    paths.get(os).map(|p| p.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default()
}

/// `p` (an absolute path of PV7) below the test root `root`.
fn below(root: &Path, p: &str) -> PathBuf {
    root.join(p.trim_start_matches('/'))
}

/// V§6.2.3 item 3 (PV7, D43 D-e, D-h): each system config path of this platform, below a test root, is read; on a
/// platform with no path, no path of another platform is read. A launch (root `/`) does not read the test root.
#[test]
fn oc2_preflight_reads_a_system_config_below_a_test_root() {
    let paths = pv7_paths(std::env::consts::OS);
    for p in &paths {
        let fx = fx();
        let file = below(&sys(&fx), p);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"model":"a/b"}"#).unwrap();
        let c = pf_ctx(&fx, &[], |_| {});
        assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file, key: "model".into() }), "{p}");
        assert_eq!(oc().preflight(&c), Ok(()), "{p}: the launch root is `/`, not the test root");
    }
    if paths.is_empty() {
        let fx = fx();
        for os in ["linux", "macos", "windows"] {
            for p in pv7_paths(os) {
                let file = below(&sys(&fx), &p);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, r#"{"model":"a/b"}"#).unwrap();
            }
        }
        assert_eq!(oc().preflight_in(&pf_ctx(&fx, &[], |_| {}), &sys(&fx)), Ok(()));
    }
}

/// OC-3 review L6: a file that starts with a byte order mark is read (its refused key is refused).
#[test]
fn oc2_preflight_reads_a_file_with_a_byte_order_mark() {
    refused_with("repo/.opencode/opencode.json", "\u{feff}{\"model\":\"a/b\"}", "model", |_| {});
    refused_with(
        "repo/opencode.jsonc",
        "\u{feff}// c\n{\"policies\":[{\"action\":\"provider.use\",\"resource\":\"*\",\"effect\":\"deny\"},],}",
        "policies",
        |_| {},
    );
}

/// OC-3 review L6: a file of at most 1 MiB is read; a larger file is skipped.
#[test]
fn oc2_preflight_skips_a_file_larger_than_1_mib() {
    let sized = |n: usize| {
        let head = r#"{"model":"a/b","pad":""#;
        let text = format!("{head}{}\"}}", "x".repeat(n - head.len() - 2));
        assert_eq!(text.len(), n);
        text
    };
    refused_with("repo/opencode.json", &sized(1 << 20), "model", |_| {});
    passes_with("repo/opencode.json", &sized((1 << 20) + 1), |_| {});
}

/// OC-3 review L6: a path that is not a regular file (a folder, a FIFO) is skipped, and the preflight reads the next
/// file. A FIFO with no writer would block a read.
#[test]
fn oc2_preflight_skips_a_path_that_is_not_a_regular_file() {
    let fx = fx();
    std::fs::create_dir_all(fx.root.join("repo/sub/opencode.json")).unwrap();
    #[cfg(unix)]
    {
        let st = std::process::Command::new("mkfifo").arg(fx.root.join("repo/sub/opencode.jsonc")).status().unwrap();
        assert!(st.success(), "mkfifo");
    }
    put(&fx, "repo/.opencode/opencode.json", r#"{"model":"a/b"}"#);
    let c = pf_ctx(&fx, &[], |_| {});
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file: fx.root.join("repo/.opencode/opencode.json"), key: "model".into() }));
}

/// V§13 item 3a: the preflight agrees with the PV1, PV2 and PV7 entries of `result.json` (OC-1). An absent entry
/// fails this test.
#[test]
fn oc2_preflight_agrees_with_the_premise_record() {
    let r = fixture("result.json");
    let vp = &r["v_premises"];
    for id in ["PV1", "PV2", "PV7"] {
        assert!(vp.get(id).is_some(), "the entry {id} is absent from result.json (OC-1)");
    }
    // PV1: the user's own OPENCODE_CONFIG_DIR folder is read only when the branch is `holds`
    let fx = fx();
    put(&fx, "ocdir/opencode.json", r#"{"model":"a/b"}"#);
    let c = pf_ctx(&fx, &[("OPENCODE_CONFIG_DIR", fx.root.join("ocdir"))], |_| {});
    let got = oc().preflight_in(&c, &sys(&fx));
    match vp["PV1"]["branch"].as_str() {
        Some("holds") => assert_eq!(got, Err(Preflight { file: fx.root.join("ocdir/opencode.json"), key: "model".into() })),
        b => assert_eq!(got, Ok(()), "PV1 branch {b:?}"),
    }
    // PV2: each case in its shape and its place
    let cases = vp["PV2"]["cases"].as_object().expect("PV2 cases");
    for (case, form, place) in [
        ("v1-project", "allow_list_without_zygo_v1", "repo/.opencode/opencode.json"),
        ("v1-user", "allow_list_without_zygo_v1", "home/.config/opencode/opencode.json"),
        ("native-project", "allow_list_without_zygo_native", "repo/.opencode/opencode.json"),
        ("native-user", "allow_list_without_zygo_native", "home/.config/opencode/opencode.json"),
    ] {
        let (_, text, key) = rule(form);
        match cases.get(case).and_then(Value::as_str) {
            Some("zygo-disabled" | "not-run") => refused_with(place, text, key, |_| {}),
            Some("zygo-enabled") => passes_with(place, text, |_| {}),
            other => panic!("PV2 case {case}: {other:?}"),
        }
    }
    // PV7: each path of this platform below a test root
    let fx = crate::fx();
    let paths = pv7_paths(std::env::consts::OS);
    let c = pf_ctx(&fx, &[], |_| {});
    for p in &paths {
        let file = below(&sys(&fx), p);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"small_model":"a/b"}"#).unwrap();
        assert_eq!(oc().preflight_in(&c, &sys(&fx)), Err(Preflight { file: file.clone(), key: "small_model".into() }), "{p}");
        std::fs::remove_file(&file).unwrap();
    }
    assert_eq!(oc().preflight_in(&c, &sys(&fx)), Ok(()));
}

/// V§13 item 3: each rule stops the launch with exit 2 and the line, and the child does not start. The launch has no
/// `HOME`, so only the project file is read. D43 (D-f): the system root of a launch is `/`, so this test (as the older
/// tests that call `preflight` or launch) reads the host's system config; a host with `/etc/opencode/opencode.json`
/// that sets a key of V§6.2.3 fails it. The CI runners have no such file.
#[test]
fn oc2_preflight_each_rule_stops_the_launch_with_exit_2_and_the_line() {
    for (name, _, text, key) in RULES {
        let l = launch_fx();
        let file = l.fx.root.join("work/.opencode/opencode.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        let (code, err) = launch(&l, &[]);
        assert_eq!(code, 2, "{name}: {err}");
        assert!(err.contains(&format!("zygo: {}: sets {key}; zygo cannot launch with it", file.display())), "{name}: {err}");
        assert!(!l.out.join("env.json").exists(), "{name}");
    }
}

// ---- Task 6: the launcher end to end ----

use std::ffi::OsString;
use std::sync::Mutex;
use zygo_launch::{LaunchOpts, Launcher};

/// The stub agent is this test binary (`stub_child`, ignored unless `ZYGO_TEST_OUT` is set).
#[test]
#[ignore]
fn stub_child() {
    let Some(out) = std::env::var_os("ZYGO_TEST_OUT").map(PathBuf::from) else { return };
    let vars: BTreeMap<String, String> =
        std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect();
    std::fs::write(out.join("env.json"), serde_json::to_vec(&vars).unwrap()).unwrap();
    let mut tree = BTreeMap::new();
    // OC-4: the session's OpenCode folder (V§6.1.4); zygo no longer names it in `OPENCODE_CONFIG_DIR`.
    if let Some(dir) = std::env::var_os("ZYGO_SESSION_DIR").map(|d| PathBuf::from(d).join("opencode")) {
        let mut todo = vec![dir.clone()];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else {
                    let rel = p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/");
                    tree.insert(rel, std::fs::read_to_string(&p).unwrap_or_default());
                }
            }
        }
    }
    std::fs::write(out.join("tree.json"), serde_json::to_vec(&tree).unwrap()).unwrap();
    let session = std::env::var_os("ZYGO_SESSION_DIR").map(PathBuf::from).map(|d| files_under(&d)).unwrap_or_default();
    std::fs::write(out.join("session.json"), serde_json::to_vec(&session).unwrap()).unwrap();
    std::fs::write(out.join("argv.json"), serde_json::to_vec(&std::env::args().collect::<Vec<_>>()).unwrap()).unwrap();
}

/// Every file under `dir`, keyed by its `/`-separated relative path, its bytes read lossily as UTF-8.
fn files_under(dir: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.is_file()
                && let Ok(b) = std::fs::read(&p)
            {
                // A locked file (`pid`) cannot be read on Windows, where locks are mandatory.
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                files.insert(rel, String::from_utf8_lossy(&b).into_owned());
            }
        }
    }
    files
}

struct Launch {
    fx: Fx,
    out: PathBuf,
    bin: PathBuf,
}

/// A stub program: a symbolic link to the test binary (a copy only where the platform has no link).
fn stub_program(to: &std::path::Path) {
    let me = std::env::current_exe().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&me, to).unwrap();
    #[cfg(not(unix))]
    std::fs::copy(&me, to).unwrap();
}

fn launch_fx() -> Launch {
    let fx = fx();
    let (out, bin) = (fx.root.join("out"), fx.root.join("bin"));
    for d in [&out, &bin, &fx.root.join("work")] {
        std::fs::create_dir_all(d).unwrap();
    }
    stub_program(&bin.join(format!("opencode{}", std::env::consts::EXE_SUFFIX)));
    Launch { fx, out, bin }
}

fn launch(l: &Launch, extra: &[(&str, &str)]) -> (i32, String) {
    let mut env = vec![(OsString::from("PATH"), OsString::from(&l.bin)), (OsString::from("ZYGO_TEST_OUT"), OsString::from(&l.out))];
    env.extend(extra.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
    if cfg!(windows)
        && let Some(v) = std::env::var_os("SystemRoot")
    {
        env.push(("SystemRoot".into(), v));
    }
    let mut o = LaunchOpts::new(Env(env), l.fx.root.join("work"), l.fx.paths.clone());
    o.builtin = Some(builtin());
    let buf: Arc<Mutex<Vec<u8>>> = Arc::default();
    o.stderr = Some(buf.clone());
    // OC-7, D55 (h): the first token `serve` gets no `--standalone`; libtest reads it as a second exact filter.
    o.args = ["serve", "--exact", "stub_child", "--ignored", "--nocapture", "--test-threads=1"].map(String::from).to_vec();
    let code = Launcher::run(&OpenCode::default(), o).code;
    let err = String::from_utf8(buf.lock().unwrap().clone()).unwrap();
    (code, err)
}

#[test]
fn launch_sets_the_opencode_environment() {
    let l = launch_fx();
    let (code, err) = launch(&l, &[("GH_TOKEN", "gh-test-value"), ("ANTHROPIC_API_KEY", "k-a"), ("OPENAI_API_KEY", "k-o")]);
    assert_eq!(code, 0, "{err}");
    let env: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(l.out.join("env.json")).expect("the child ran")).unwrap();
    assert_eq!(env["ZYGO_AGENT"], "opencode");
    assert_eq!(env["GH_TOKEN"], "gh-test-value");
    assert!(!env.contains_key("ANTHROPIC_API_KEY") && !env.contains_key("OPENAI_API_KEY"));
    let tree: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(l.out.join("tree.json")).unwrap()).unwrap();
    assert!(tree.contains_key("plugins/zygo/index.js"), "{:?}", tree.keys());
    assert!(!tree.contains_key("skills/zygo-zygo-cli/SKILL.md"), "the binary writes no client skill");
    let cfg: Value = serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
    // OC-1: apiKey is a `{file:}` reference to the session's `token` file, not the token.
    let key = cfg["providers"]["zygo"]["settings"]["apiKey"].as_str().unwrap();
    assert_eq!(key, format!("{{file:{}/token}}", env["ZYGO_SESSION_DIR"].replace('\\', "/")));
    // C3: the token lives only in the session's `token` file, never in another file, the environment, argv or stderr.
    let session: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(l.out.join("session.json")).unwrap()).unwrap();
    for f in ["token", "view.json", "session.log", "opencode/plugins/zygo/index.js"] {
        assert!(session.contains_key(f), "{f}: {:?}", session.keys());
    }
    let token = session["token"].trim();
    assert!(token.len() > 8 && !key.contains(token));
    for (k, v) in &env {
        assert!(!v.contains(token), "{k}");
    }
    let leaks: Vec<&String> = session.iter().filter(|(k, v)| *k != "token" && v.contains(token)).map(|(k, _)| k).collect();
    assert!(leaks.is_empty(), "the token is in {leaks:?}");
    let argv: Vec<String> = serde_json::from_slice(&std::fs::read(l.out.join("argv.json")).unwrap()).unwrap();
    assert!(argv.iter().all(|a| !a.contains(token)), "{argv:?}");
    assert!(!err.contains(token), "{err}");
}

#[test]
fn a_project_config_that_defines_provider_zygo_stops_the_launch() {
    let l = launch_fx();
    let file = l.fx.root.join("work/.opencode/opencode.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, r#"{"provider":{"zygo":{}}}"#).unwrap();
    let (code, err) = launch(&l, &[]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains(&file.display().to_string()) && err.contains("provider.zygo"), "{err}");
    assert!(!l.out.join("env.json").exists());
}

// ---- L2: session arguments and member events ----

/// One flag row of a pinned OpenCode 2 help file: its names (as the help gives them) and whether it takes a value.
struct HelpRow {
    names: Vec<String>,
    typed: bool,
}

/// The flag rows of each file of `fixtures/opencode/help/`, with the file name: each line that starts with spaces
/// and then `--`; the text before the first run of two spaces is the names, split at `, `; a word after the last name
/// is the value type (`string`, `integer`, `choice`, `key=value`, `<…>`), and `[=name]` takes a value only with `=`.
fn oc2_help_rows() -> Vec<(String, Vec<HelpRow>)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/help");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut out = Vec::new();
    for p in files {
        let text = std::fs::read_to_string(&p).unwrap();
        let mut rows = Vec::new();
        for l in text.lines().filter(|l| l.starts_with(' ') && l.trim_start().starts_with("--")) {
            let head = l.trim().split("  ").next().unwrap();
            let mut names = Vec::new();
            let mut kind = "";
            for part in head.split(", ") {
                let (name, rest) = part.split_once(' ').unwrap_or((part, ""));
                names.push(name.to_string());
                kind = rest;
            }
            rows.push(HelpRow { names, typed: !kind.is_empty() && kind != "[=name]" });
        }
        out.push((p.file_name().unwrap().to_string_lossy().into_owned(), rows));
    }
    out
}

/// Option names of the pinned OpenCode 2 help files (W4's test parser, on `fixtures/opencode/help/`).
fn help_names() -> BTreeSet<String> {
    oc2_help_rows().into_iter().flat_map(|(_, rows)| rows).flat_map(|r| r.names).collect()
}

#[test] // item 9, V§6.3.1, AU30 (D61 b-f, u); W§8.3, AU3: the session flags of W4
fn oc2_cli_flag_tables_follow_the_pinned_help() {
    use zygo_core::client::opencode::{ARG_FLAGS, COMMAND_BOOLEANS, GLOBAL_BOOLEANS};
    use zygo_core::client::{ArgClass, Arity};
    let files = oc2_help_rows();
    assert_eq!(files.len(), 27);
    let rows: Vec<&HelpRow> = files.iter().flat_map(|(_, r)| r).collect();
    let help = help_names();
    // D61 (u, aa): the 1.x rows that carry a secret, a URL with user info or `KEY=VALUE` stay as Remove rows (W-C7); no
    // other row is outside the help. `--env` keeps its 1.x variadic value.
    let secret = ["-p", "--password", "-u", "--username", "--token", "--attach", "--env"];
    let table: BTreeSet<String> = ARG_FLAGS.iter().flat_map(|f| f.names.iter().map(|n| n.to_string())).collect();
    let mut want = help.clone();
    want.extend(secret.iter().map(|n| n.to_string()));
    assert_eq!(table, want);
    for f in ARG_FLAGS.iter().filter(|f| f.names.iter().any(|n| secret.contains(n))) {
        let arity = if f.names == ["--env"] { Arity::Variadic } else { Arity::Required };
        assert_eq!((f.arity, f.class), (arity, ArgClass::Remove), "{:?}", f.names);
    }
    let session = ["-c", "--continue", "-s", "--session", "--fork"];
    let keep = ["-m", "--model", "--agent", "--format", "--thinking", "--auto", "--log-level", "--print-logs", "--replay", "--port", "--hostname"];
    for r in &rows {
        let long = r.names[0].as_str();
        let f = ARG_FLAGS.iter().find(|f| f.names.last() == Some(&long)).unwrap_or_else(|| panic!("{long}: no row"));
        let arity = if r.typed { Arity::Required } else { Arity::None };
        let class = if session.contains(&long) {
            ArgClass::Session
        } else if keep.contains(&long) {
            ArgClass::Keep
        } else {
            ArgClass::Remove
        };
        assert_eq!((f.arity, f.class), (arity, class), "{long}");
    }
    // D61 (d): a short letter with two owners is on the row of the V§6.3.1 table
    let row_of = |n: &str| ARG_FLAGS.iter().find(|f| f.names.contains(&n)).unwrap().names;
    assert_eq!(row_of("-f"), ["-f", "--file"]);
    assert_eq!(row_of("-m"), ["-m", "--model"]);
    assert_eq!(row_of("--force"), ["--force"]);
    assert_eq!(row_of("--method"), ["--method"]);
    let booleans =
        |rows: &mut dyn Iterator<Item = &HelpRow>| -> BTreeSet<String> { rows.filter(|r| !r.typed).flat_map(|r| r.names.clone()).collect() };
    let root = &files.iter().find(|(n, _)| n == "opencode.txt").unwrap().1;
    let global: BTreeSet<String> = GLOBAL_BOOLEANS.iter().map(|n| n.to_string()).collect();
    assert_eq!(global, booleans(&mut root.iter()));
    assert_eq!(global.len(), GLOBAL_BOOLEANS.len());
    let mut all = booleans(&mut rows.iter().copied());
    all.remove("-f");
    let command: BTreeSet<String> = COMMAND_BOOLEANS.iter().map(|n| n.to_string()).collect();
    assert_eq!(command, all);
    assert_eq!(command.len(), COMMAND_BOOLEANS.len());
    assert!(global.is_subset(&command), "D61 (t): the walk reads COMMAND_BOOLEANS");

    let oc = OpenCode::default();
    let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let names = zygo_workspace::args::session_flags("opencode".parse::<Agent>().unwrap());
    assert_eq!(names, ["-c", "--continue", "-s", "--session", "--fork"]);
    for f in names {
        assert!(help.contains(f), "{f} is not in the pinned --help");
        assert!(oc.has_session_arg(&s(&["--model", "zygo/lead", f, "ses_1"])), "{f}");
    }
    assert!(oc.has_session_arg(&s(&["--session=ses_1"])));
    assert!(!oc.has_session_arg(&s(&["run", "--model", "zygo/lead", "--print-logs"])));
    assert!(!oc.has_session_arg(&s(&["--", "-s"])));
    assert!(oc.preassign_args("ses_1").is_empty());
    assert_eq!(oc.resume_args("ses_1"), s(&["--session=ses_1"]));
    assert_eq!(oc.resume_args("-x"), s(&["--session=-x"])); // one token: an id that starts with `-` stays the value (AU3)
    assert!(oc.has_session_arg(&oc.resume_args("-x")));
    assert!(help.contains("--session"));
}

#[test] // M5 round 3 finding 1: `new` takes the zygo binary that the plugin and the hooks run
fn new_takes_the_given_binary() {
    let z = PathBuf::from("/opt/zygo/bin/zygo");
    assert_eq!(OpenCode::new(z.clone()).zygo, z);
}

// ---- OC-4: the session folder by path (V§6.1.4, V§6.4.1, V§6.4.9, V-D5, V-G4; PV1 `holds`; V§13 items 1, 6 and 7) ----

/// The absolute path of `rel` (`/`-separated) in the session's OpenCode folder, in the form the inline config gives.
fn oc_path(c: &LaunchCtx, rel: &str) -> String {
    let p = rel.split('/').fold(c.session_dir.root.join("opencode"), |p, s| p.join(s));
    zygo_core::paths::plain(&p).to_string_lossy().into_owned()
}

/// V§13 item 6, first form (PV1 `holds`): `build` sets `OPENCODE_CONFIG_CONTENT` and no `OPENCODE_CONFIG_DIR`. The
/// OC-4 tests are the first form of items 6 and 7; they hold only while the PV1 entry of `result.json` is `holds`.
#[test]
fn oc2_folder_build_sets_the_inline_config_only() {
    assert_eq!(fixture("result.json")["v_premises"]["PV1"]["branch"], "holds", "PV1 branch: the OC-4 tests need the first form");
    let fx = fx();
    let (spec, _) = built(&with_plugins(&fx, vec![acme(&fx)], &[], &[]));
    assert_eq!(spec.env.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["OPENCODE_CONFIG_CONTENT"]);
}

/// V§13 item 6, first form (V-D5, V-G4): a launch gives the child no `OPENCODE_CONFIG_DIR` of zygo, and the user's own
/// value reaches the child without change. zygo writes no file in the user's folder (V-C2).
#[test]
fn oc2_folder_the_user_config_dir_reaches_the_child_unchanged() {
    let l = launch_fx();
    let user_dir = l.fx.root.join("user-opencode");
    std::fs::create_dir_all(&user_dir).unwrap();
    let empty = |after: &str| {
        let left: Vec<PathBuf> = std::fs::read_dir(&user_dir).unwrap().flatten().map(|e| e.path()).collect();
        assert!(left.is_empty(), "V-C2: zygo wrote into the user's folder ({after}): {left:?}");
    };
    let (code, err) = launch(&l, &[]);
    assert_eq!(code, 0, "{err}");
    let env: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(l.out.join("env.json")).expect("the child ran")).unwrap();
    assert!(env.contains_key("OPENCODE_CONFIG_CONTENT"));
    assert!(!env.contains_key("OPENCODE_CONFIG_DIR"), "{:?}", env.get("OPENCODE_CONFIG_DIR"));
    empty("no variable");
    let user = user_dir.to_string_lossy().into_owned();
    for v in [user.as_str(), "rel/oc", ""] {
        let (code, err) = launch(&l, &[("OPENCODE_CONFIG_DIR", v)]);
        assert_eq!(code, 0, "{err}");
        let env: BTreeMap<String, String> = serde_json::from_slice(&std::fs::read(l.out.join("env.json")).unwrap()).unwrap();
        assert_eq!(env.get("OPENCODE_CONFIG_DIR").map(String::as_str), Some(v), "{v:?}");
        empty(v);
    }
}

/// V§13 items 1 and 7, first form (PV1 `holds`): the zygo plugin is `plugins/zygo/index.js`, a §15 plugin file is
/// `plugins/plugin-<plugin>/index.js` (a byte copy), and the inline `plugins` and `skills` lists hold the absolute path
/// of each delivered plugin folder (the zygo plugin first) and of each delivered skill folder.
#[test]
fn oc2_folder_plugins_and_skills_are_named_by_absolute_path() {
    let fx = fx();
    let c = with_plugins(&fx, vec![client_plugin(&fx), acme(&fx)], &[], &[]);
    let (_, cfg) = built(&c);
    let oc_dir = c.session_dir.root.join("opencode");
    let plugin = text(&oc_dir.join("plugins/zygo/index.js"));
    assert!(!plugin.contains("__ZYGO_PATH__") && plugin.contains(r#""/opt/zy go/zygo""#));
    assert!(!oc_dir.join("plugins/zygo.js").exists());
    assert_eq!(text(&oc_dir.join("plugins/plugin-acme/index.js")), "export default {}\n");
    assert!(!oc_dir.join("plugins/plugin-acme.js").exists());
    assert_eq!(cfg["plugins"], json!([oc_path(&c, "plugins/zygo"), oc_path(&c, "plugins/plugin-acme")]));
    let skills: Vec<String> = cfg["skills"].as_array().expect("a skills list").iter().map(|s| s.as_str().unwrap().to_string()).collect();
    let on_disk: BTreeSet<String> = std::fs::read_dir(oc_dir.join("skills"))
        .unwrap()
        .flatten()
        .map(|e| oc_path(&c, &format!("skills/{}", e.file_name().to_string_lossy())))
        .collect();
    assert_eq!(skills.iter().cloned().collect::<BTreeSet<_>>(), on_disk);
    assert_eq!(skills.len(), on_disk.len(), "{skills:?}");
    assert!(skills.contains(&oc_path(&c, "skills/zygo-zygo-cli")) && skills.contains(&oc_path(&c, "skills/acme-review")), "{skills:?}");
    for p in cfg["plugins"].as_array().unwrap().iter().chain(cfg["skills"].as_array().unwrap()) {
        let p = Path::new(p.as_str().unwrap());
        assert!(p.is_absolute() && p.is_dir(), "{}", p.display());
    }
    // Without delivered plugins: the zygo plugin alone, and no skill.
    let c = ctx(&fx, |_| {});
    let (_, cfg) = built(&c);
    assert_eq!(cfg["plugins"], json!([oc_path(&c, "plugins/zygo")]));
    assert!(cfg.get("skills").is_none_or(|l| l.as_array().unwrap().is_empty()));
}

// ---- pins `<model>@<provider>` (auth providers design A§5.3, A-D22) ----

/// The pick compares the model part with the roles; the value reaches OpenCode unchanged.
#[test]
fn model_pin_passes_through_and_compares_the_model_part() {
    for (a, want) in [
        (&["-m", "zygo/code@anthropic"][..], "code"),
        (&["--model=zygo/lead@claude"], "lead"),
        (&["--model", "claude-opus-5-5@claude"], "claude-opus-5-5"),
        (&["-m", "zygo/a@b@c"], "a@b"),
        (&["-m", "zygo/@c"], ""),
        (&["-m", "zygo/code@"], "code"),
    ] {
        assert_eq!(picked(a).as_deref(), Some(want), "{a:?}");
    }
    let fx = fx();
    // The TUI pick goes into the inline config as typed.
    let c = ctx(&fx, |c| c.args = vec!["-m".into(), "zygo/code@anthropic".into()]);
    let (spec, cfg) = built(&c);
    assert_eq!(cfg["model"], "zygo/code@anthropic");
    assert!(!spec.args.iter().any(|a| a == "-m"), "{:?}", spec.args);
    // A subcommand keeps its flags: the value is passed on as typed.
    let c = ctx(&fx, |c| c.args = ["run", "-m", "zygo/lead@claude", "hi"].map(String::from).to_vec());
    let (spec, _) = built(&c);
    assert!(spec.args.windows(2).any(|w| w == ["-m", "zygo/lead@claude"]), "{:?}", spec.args);
}

/// A role pinned in the config: its limit comes from the model part's catalog row.
#[test]
fn model_limit_of_a_pinned_role_uses_the_model_part() {
    let fx = fx();
    let limit = |c: &LaunchCtx| built(c).1["providers"]["zygo"]["models"]["lead"]["limit"].clone();
    let c = ctx(&fx, |c| {
        let m = lead_model(c);
        m.soft_context_window = Some(600_000);
        m.facts.as_mut().unwrap().max_output_tokens = 64_000;
        let r = c.config.roles.get_mut("lead").unwrap();
        r.model = format!("{}@claude", r.model);
    });
    assert_eq!(limit(&c), json!({"context": 600000, "output": 64000}));
}

// AP-8, auth providers design A§5.4 (A-D24): OpenCode sends no Claude login.

/// `decide` for OpenCode on the built-in layer and `user`, with a key for `ANTHROPIC_API_KEY` when `key`.
fn oc_mode(user: &str, key: bool, flag: Option<&str>) -> Result<zygo_proxy::session::LaunchMode, zygo_launch::launch_mode::PinRefused> {
    struct Keys(bool);
    impl zygo_proxy::provider::KeyResolver for Keys {
        fn resolve(&self, r: &zygo_config::KeyRef) -> Option<zygo_config::keys::Secret> {
            matches!(r, zygo_config::KeyRef::Env(n) if self.0 && n == "ANTHROPIC_API_KEY").then(|| zygo_config::keys::Secret::new("k"))
        }
    }
    let fx = fx();
    std::fs::write(&fx.paths.config_file, user).unwrap();
    let cfg = load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, builtin()).unwrap();
    let p = zygo_config::profile::select(&cfg, None);
    let keys = zygo_launch::launch_mode::KeySource::Local(&Keys(key));
    zygo_launch::launch_mode::decide(&cfg, p.as_ref(), "opencode".parse().unwrap(), keys, flag)
}

#[test]
fn launch_mode_opencode_drops_an_unpinned_claude_route() {
    use zygo_proxy::session::LaunchMode;
    assert_eq!(oc_mode("", false, None), Ok(LaunchMode::Key));
    assert_eq!(oc_mode("", true, None), Ok(LaunchMode::Key));
    assert_eq!(oc_mode("", false, Some("claude-opus-5-5")), Ok(LaunchMode::Key));
}

#[test]
fn launch_mode_opencode_refuses_a_role_pinned_to_claude() {
    let refused = |user: &str, flag: Option<&str>| oc_mode(user, true, flag).unwrap_err().to_string();
    let want = |role: &str| format!("{role} is pinned to claude, which needs Claude Code");
    assert_eq!(refused("[role.code]\nmodel = \"claude-sonnet-5-5@claude\"\n", None), want("code"));
    assert_eq!(refused("", Some("lead@claude")), want("lead"));
    assert_eq!(refused("", Some("claude-opus-5-5@claude")), want("claude-opus-5-5"));
    let e = oc_mode("[role.read]\nmodel = \"claude-haiku-5-5@claude\"\n", true, None).unwrap_err();
    assert_eq!(e.role, "read");
    // A pin to an `api-key` provider is no refusal.
    assert!(oc_mode("[role.code]\nmodel = \"claude-sonnet-5-5@anthropic\"\n", true, None).is_ok());
}

#[cfg(unix)]
#[test]
fn launch_mode_opencode_pinned_to_claude_exits_2_before_the_session() {
    use std::os::unix::fs::PermissionsExt;
    for (user, args, role) in [
        ("[role.code]\nmodel = \"claude-sonnet-5-5@claude\"\n", vec![], "code"),
        ("", vec!["--model".to_string(), "zygo/lead@claude".to_string()], "lead"),
        ("[profile.p]\noverrides = { read = \"claude-haiku-5-5@claude\" }\n[user]\ndefault_profile = \"p\"\n", vec![], "read"),
    ] {
        let fx = fx();
        let bin = fx.root.join("bin");
        let work = fx.root.join("work");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let p = bin.join("opencode");
        std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(&fx.paths.config_file, user).unwrap();
        let env = Env(vec![("PATH".into(), bin.into_os_string()), ("HOME".into(), fx.root.join("home").into_os_string())]);
        let mut o = zygo_launch::LaunchOpts::new(env, work, fx.paths.clone());
        o.builtin = Some(builtin());
        let err: Arc<std::sync::Mutex<Vec<u8>>> = Arc::default();
        o.stderr = Some(err.clone());
        o.args = args;
        assert_eq!(zygo_launch::Launcher::run(&oc(), o).code, 2, "{role}");
        let text = String::from_utf8_lossy(&err.lock().unwrap()).into_owned();
        assert!(text.lines().any(|l| l == format!("zygo: {role} is pinned to claude, which needs Claude Code")), "{text}");
        assert_eq!(std::fs::read_dir(&fx.paths.sessions_dir).map_or(0, |d| d.count()), 0);
    }
}

fn role_effort_all_roles(c: &mut LaunchCtx) {
    let mk = |m: &str, d: &str, p: &str, w: bool| zygo_config::Role {
        model: m.into(),
        description: d.into(),
        prompt: p.into(),
        writes: w,
        ..Default::default()
    };
    c.config.roles = BTreeMap::from([
        ("lead".into(), mk("claude-opus-5-5", "D-lead", "P-lead", false)),
        ("design".into(), mk("claude-fable-5", "D-design", "P-design", true)),
        ("plan".into(), mk("claude-opus-5-5", "D-plan", "P-plan", false)),
        ("triage".into(), mk("claude-opus-5-5", "D-triage", "P-triage", false)),
        ("review".into(), mk("claude-sonnet-5-5", "D-review", "P-review", false)),
        ("code".into(), mk("gpt-x-test", "D-code", "P-code", true)),
        ("read".into(), mk("claude-haiku-4-5", "D-read", "P-read", false)),
    ]);
    c.config.custom_roles = BTreeMap::from([(
        "probe".into(),
        CustomRole { model: "claude-haiku-4-5".into(), description: "D-probe".into(), prompt: "P-probe".into(), writes: false },
    )]);
}

#[test]
fn role_effort_opencode_defaults_scoped_choices_custom_disabled_and_models() {
    let fx = fx();
    let c = ctx(&fx, role_effort_all_roles);
    let (_, cfg) = built(&c);
    assert_valid(&cfg);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/lead#medium");
    assert_eq!(cfg["agents"]["plan"]["model"], "zygo/plan#medium");
    assert_eq!(cfg["agents"]["general"]["model"], "zygo/code#medium");
    assert_eq!(cfg["agents"]["explore"]["model"], "zygo/read#medium");
    assert_eq!(cfg["agents"]["title"]["model"], "zygo/read#medium");
    for r in ["design", "plan", "review", "code", "read"] {
        assert_eq!(cfg["agents"][format!("zygo-{r}")]["model"], format!("zygo/{r}#medium"), "{r}");
    }
    assert_eq!(cfg["agents"]["zygo-triage"]["model"], "zygo/triage#high");
    assert_eq!(cfg["agents"]["zygo-probe"]["model"], "zygo/probe", "custom role unchanged");
    // Profile model entries stay plain (no variants/body injected).
    for (k, m) in cfg["providers"]["zygo"]["models"].as_object().unwrap() {
        assert!(m.get("body").is_none() && m.get("variants").is_none(), "{k}");
    }

    // Main role triage defaults to high; custom main role stays plain; non-lead/plan built-in updates build.
    let c = ctx(&fx, |c| {
        role_effort_all_roles(c);
        c.config.main_role = "triage".into();
    });
    let (_, cfg) = built(&c);
    assert_valid(&cfg);
    assert_eq!(cfg["model"], "zygo/triage#high");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/triage#high");
    assert_eq!(cfg["agents"]["zygo-lead"]["model"], "zygo/lead#medium");

    let c = ctx(&fx, |c| {
        role_effort_all_roles(c);
        c.config.main_role = "probe".into();
        c.config.roles.remove("read");
    });
    let (_, cfg) = built(&c);
    assert_valid(&cfg);
    assert_eq!(cfg["model"], "zygo/probe");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/probe");
    assert_eq!(cfg["agents"]["title"]["model"], "zygo/probe");

    // Scoped ctx.role_effort overrides (low & high), disabled role stays absent.
    let c = ctx(&fx, |c| {
        role_effort_all_roles(c);
        c.config.roles.remove("review");
        c.role_effort = BTreeMap::from([
            ("lead".into(), zygo_core::RoleEffort::Low),
            ("triage".into(), zygo_core::RoleEffort::Low),
            ("code".into(), zygo_core::RoleEffort::High),
            ("read".into(), zygo_core::RoleEffort::High),
        ]);
    });
    let (_, cfg) = built(&c);
    assert_valid(&cfg);
    assert_eq!(cfg["model"], "zygo/lead#low");
    assert_eq!(cfg["agents"]["build"]["model"], "zygo/lead#low");
    assert_eq!(cfg["agents"]["general"]["model"], "zygo/code#high");
    assert_eq!(cfg["agents"]["explore"]["model"], "zygo/read#high");
    assert_eq!(cfg["agents"]["title"]["model"], "zygo/read#high");
    assert_eq!(cfg["agents"]["zygo-triage"]["model"], "zygo/triage#low");
    assert_eq!(cfg["agents"]["zygo-code"]["model"], "zygo/code#high");
    assert_eq!(cfg["agents"]["zygo-design"]["model"], "zygo/design#medium");
    assert!(cfg["agents"].get("zygo-review").is_none());
    assert_eq!(cfg["agents"]["zygo-probe"]["model"], "zygo/probe");
}

#[test]
fn role_effort_opencode_explicit_choices_resume_transport_and_fixture_agreement() {
    let fx = fx();
    // Explicit TUI picks (lower, higher, bare model, pinned with variant) win over inline defaults.
    for (flag, want_model, pin_key) in [
        ("zygo/lead#low", "zygo/lead#low", None),
        ("zygo/lead#high", "zygo/lead#high", None),
        ("zygo/lead", "zygo/lead", None),
        ("zygo/lead@prov#high", "zygo/lead@prov#high", Some("lead@prov")),
    ] {
        let c = ctx(&fx, |c| {
            role_effort_all_roles(c);
            c.args = vec!["-m".into(), flag.into()];
        });
        let (_, cfg) = built(&c);
        assert_valid(&cfg);
        assert_eq!(cfg["model"], want_model, "{flag}");
        assert_eq!(cfg["agents"]["build"]["model"], want_model, "{flag}");
        if let Some(k) = pin_key {
            assert!(cfg["providers"]["zygo"]["models"].get(k).is_some(), "{flag}");
            assert!(cfg["providers"]["zygo"]["models"].get("lead@prov#high").is_none(), "{flag}");
        }
    }

    // Resume with `run --session=<id> -m zygo/lead#low` preserves explicit arg for OpenCode CLI.
    let c = ctx(&fx, |c| {
        role_effort_all_roles(c);
        c.args = vec!["run".into(), "--session=ses_1".into(), "-m".into(), "zygo/lead#low".into(), "hi".into()];
    });
    let (spec, cfg) = built(&c);
    assert_valid(&cfg);
    assert_eq!(cfg["model"], "zygo/lead#medium");
    assert!(spec.args.windows(2).any(|w| w == ["-m", "zygo/lead#low"]));

    // Local-only session retains native defaults without zygo-managed roles or model.
    let c = ctx(&fx, |c| {
        role_effort_all_roles(c);
        c.transport = zygo_core::Transport::LocalOnly;
        c.proxy = None;
    });
    let (_, cfg) = built(&c);
    assert!(cfg.get("model").is_none());
    assert!(cfg["agents"].as_object().unwrap().is_empty());

    // Generated settings agree with versioned native evidence.
    let ev: Value =
        serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/opencode/role-effort.json")).unwrap()).unwrap();
    assert_eq!(ev["client"], "opencode");
    let obs = &ev["observations"];
    assert_eq!(obs["main_hash_low"][0]["effort"], "low");
    assert_eq!(obs["main_hash_medium"][0]["effort"], "medium");
    assert_eq!(obs["main_hash_high"][0]["effort"], "high");
    assert_eq!(obs["main_hash_pinned_high"][0]["model"], "lead@prov");
    assert_eq!(obs["main_hash_pinned_high"][0]["effort"], "high");
    assert!(obs["main_no_variant"][0]["effort"].is_null());
    assert_eq!(obs["cli_m_low_overrides_inline_medium"][0]["effort"], "low");
    assert_eq!(obs["cli_m_high_overrides_inline_medium"][0]["effort"], "high");
    assert!(obs["cli_m_no_variant_overrides_inline_medium"][0]["effort"].is_null());
    assert_eq!(obs["cli_m_pinned_low_overrides_inline_medium"][0]["model"], "lead@prov");
    assert_eq!(obs["cli_m_pinned_low_overrides_inline_medium"][0]["effort"], "low");
    assert_eq!(obs["user_model_body_high_overrides_inline_medium"][0]["effort"], "high");
    assert_eq!(obs["resume_cli_low"][0]["effort"], "low");
    assert!(obs["external_agent_untouched"].as_array().unwrap().iter().any(|r| r["effort"].is_null() && r["model"] == "lead"));
}

#[test]
fn role_effort_opencode_picked_pin_and_model_strip_effort_suffix() {
    assert_eq!(oc().picked_pin(&["-m".into(), "zygo/lead@prov#high".into()]).as_deref(), Some("lead@prov"));
    assert_eq!(oc().picked_pin(&["--model=zygo/lead@claude#high".into()]).as_deref(), Some("lead@claude"));
    assert_eq!(oc().picked_pin(&["-m".into(), "zygo/lead#low".into()]).as_deref(), Some("lead"));
    assert_eq!(picked(&["-m", "zygo/lead#low"]).as_deref(), Some("lead"));
    assert_eq!(picked(&["-m", "zygo/lead@prov#high"]).as_deref(), Some("lead"));

    // Provider pin check with `#high` suffix refuses a `claude` pin on OpenCode.
    let pin = oc().picked_pin(&["-m".into(), "zygo/lead@claude#high".into()]);
    let err = oc_mode("", true, pin.as_deref()).unwrap_err();
    assert_eq!(err.role, "lead");
    assert_eq!(err.provider, "claude");

    // Non-claude pin with `#high` suffix matches the provider pin cleanly.
    assert!(oc_mode("", true, oc().picked_pin(&["-m".into(), "zygo/lead@anthropic#high".into()]).as_deref()).is_ok());

    // Effective role lookup resolves `lead` from `-m zygo/lead#low`.
    let fx = fx();
    let c = ctx(&fx, role_effort_all_roles);
    assert_eq!(oc().picked_role(&["-m".into(), "zygo/lead#low".into()], &c.config).as_deref(), Some("lead"));
}
