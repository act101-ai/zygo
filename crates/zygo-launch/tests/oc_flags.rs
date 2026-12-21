//! OP-2: the OpenCode 2 launch flags (V§6.1.2, V§6.1.3, V§6.3.2, V§6.3.3): the shared service is never reached, `--auto`
//! is never doubled, a pinned pick reaches the proxy, `acp` follows PV6, and a recorded `session.deleted` event ends a
//! main session. No process-environment change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_launch::client::opencode::OpenCode;
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, LaunchCtx, PluginValue};
use zygo_proxy::session::SessionConfig;

fn fixture(rel: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode").join(rel);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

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

fn view() -> SessionView {
    SessionView {
        session: "S1".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        results: true,
        compact_tool: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
}

/// A launch context with `args`; `yolo` as given. The built-in layer has no marketplace (no network).
fn ctx(fx: &Fx, args: &[&str], yolo: bool) -> LaunchCtx {
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    let cfg = Arc::new(load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, builtin).unwrap());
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
    LaunchCtx {
        agent: "opencode".parse::<Agent>().unwrap(),
        program: PathBuf::from("opencode"),
        agent_version: "2.4.3".into(),
        cfg,
        profile: None,
        session: "S1".into(),
        session_dir: sd,
        transport: zygo_core::Transport::Proxy,
        proxy: Some(zygo_launch::adapter::ProxyConnection {
            url: "http://127.0.0.1:4/".parse().unwrap(),
            token: "tok-42".into(),
            mode: zygo_proxy::session::LaunchMode::Key,
        }),
        config,
        role_effort: Default::default(),
        view: v,
        effective_role: Some("lead".into()),
        repo: None,
        work: None,
        plugins: PluginValue::none(),
        args: args.iter().map(|s| s.to_string()).collect(),
        yolo,
        compact: None,
        cwd: fx.root.join("work"),
        repo_root: None,
        env: Env(vec![("HOME".into(), fx.root.join("home").into_os_string())]),
        paths: fx.paths.clone(),
    }
}

fn oc() -> OpenCode {
    OpenCode { zygo: PathBuf::from("/opt/zygo") }
}

/// The child argv and the inline config of one launch.
fn built(fx: &Fx, args: &[&str], yolo: bool) -> (Vec<String>, Value) {
    let spec = oc().build(&ctx(fx, args, yolo)).unwrap();
    let (_, text) = spec.env.iter().find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT").expect("OPENCODE_CONFIG_CONTENT");
    (spec.args, serde_json::from_str(text).unwrap())
}

fn refusal(args: &[&str]) -> Option<String> {
    let fx = fx();
    oc().refusal(&ctx(&fx, args, false))
}

/// [phase5:77]: a token before `--` that turns `--standalone` off is refused, so no child uses the shared service
/// (OC-PARSE P11: OpenCode accepts each of the three forms and then does not start a private server).
#[test]
fn standalone_turned_off_is_refused() {
    for args in [
        &["--standalone=false"][..],
        &["--standalone", "false"],
        &["--no-standalone"],
        &["run", "--no-standalone", "hi"],
        &["session", "list", "--standalone=false"],
        &["--standalone=0"],
        &["--standalone=no"],
        &["run", "--standalone=", "hi"],
    ] {
        let line = refusal(args).unwrap_or_else(|| panic!("{args:?} is not refused"));
        assert!(line.contains("--standalone") && line.contains("private"), "{args:?}: {line}");
    }
    // not off: no refusal, and one `--standalone` in the child argv
    for args in [&["--standalone"][..], &["--standalone=true"], &["--", "--no-standalone"], &["run", "--", "--standalone=false"]] {
        assert_eq!(refusal(args), None, "{args:?}");
    }
    let fx = fx();
    let (argv, _) = built(&fx, &["--standalone"], false);
    assert_eq!(argv, ["--standalone"]);
}

/// [phase5:97]: `--yolo` with a typed `--auto` gives one `--auto` (OC-PARSE P10: two give exit 1).
#[test]
fn yolo_with_a_typed_auto_gives_one_auto() {
    let fx = fx();
    for args in [&["--auto"][..], &["--auto=true"], &["run", "--auto", "hi"], &["run", "hi", "--auto"]] {
        let (argv, _) = built(&fx, args, true);
        let n = argv.iter().filter(|a| a.split('=').next() == Some("--auto")).count();
        assert_eq!(n, 1, "{args:?}: {argv:?}");
    }
    // no typed flag: `--yolo` still adds its one
    let (argv, _) = built(&fx, &["run", "hi"], true);
    assert_eq!(argv, ["run", "--standalone", "--auto", "hi"]);
    // after `--` is a message, not a flag
    let (argv, _) = built(&fx, &["run", "--", "--auto"], true);
    assert_eq!(argv.iter().filter(|a| *a == "--auto").count(), 2, "{argv:?}");
}

fn zygo_models(cfg: &Value) -> &serde_json::Map<String, Value> {
    cfg["providers"]["zygo"]["models"].as_object().unwrap()
}

/// [phase6:22], premise (c) `holds` (OpenCode 2.4.3, `-m zygo/lead@anthropic`: the model key `lead@anthropic` is used
/// and the request model is `lead@anthropic`): a pick of `zygo/<role>@<provider>` makes the key in `providers.zygo.models`.
#[test]
fn a_pinned_pick_is_a_model_key_of_the_zygo_provider() {
    let fx = fx();
    for (args, argv_keeps) in [
        (&["--model", "zygo/code@openai"][..], false),
        (&["-m", "zygo/code@openai"], false),
        (&["--model=zygo/code@openai"], false),
        (&["-m=zygo/code@openai"], false),
        (&["run", "-m", "zygo/code@openai", "hi"], true),
        (&["run", "-m=zygo/code@openai", "hi"], true),
        (&["run", "--model=zygo/code@openai", "hi"], true),
        (&["mini", "-m", "zygo/code@openai"], true),
    ] {
        let (argv, cfg) = built(&fx, args, false);
        let models = zygo_models(&cfg);
        let m = models.get("code@openai").unwrap_or_else(|| panic!("{args:?}: no key code@openai in {:?}", models.keys()));
        assert_eq!(m["name"], "code@openai", "{args:?}");
        assert_eq!(m["limit"], models["code"]["limit"], "{args:?}");
        assert!(models.contains_key("code") && models.contains_key("lead"), "{args:?}: the role keys stay");
        assert_eq!(argv.iter().any(|a| a.contains("code@openai")), argv_keeps, "{args:?}: {argv:?}");
        if !argv_keeps {
            assert_eq!(cfg["model"], "zygo/code@openai", "{args:?}");
            assert_eq!(cfg["agents"]["build"]["model"], "zygo/code@openai", "{args:?}");
        }
    }
    // no pin, another provider, an unknown role: no new key
    let roles = zygo_models(&built(&fx, &[], false).1).len();
    for args in [
        &["--model", "zygo/code"][..],
        &["run", "-m", "anthropic/claude-x@y", "hi"],
        &["--model", "zygo/nosuch@x"],
        &["run", "hi", "--", "-m", "zygo/code@openai"],
    ] {
        assert_eq!(zygo_models(&built(&fx, args, false).1).len(), roles, "{args:?}");
    }
}

/// [phase5:16], [phase5:83]: PV6 `holds` with its record, so `refusal` passes `acp`.
#[test]
fn acp_follows_a_pv6_record_that_holds() {
    let pv6 = &fixture("result.json")["v_premises"]["PV6"];
    assert_eq!(pv6["result"], "holds");
    assert_eq!(pv6["branch"], "holds");
    assert_eq!(pv6["version"], "2.4.3");
    assert_eq!(pv6["evidence"], json!(["fixtures/opencode/v-premises/pv6-acp.txt"]));
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/v-premises/pv6-acp.txt")).unwrap();
    for line in [
        "server is the acp process or below it: yes",
        "mark in the server environment: yes",
        "--service in a command line: no",
        "processes left after the end of acp: 0",
    ] {
        assert!(text.lines().any(|l| l == line), "{line}");
    }
    assert_eq!(refusal(&["acp"]), None);
    // the other service commands stay refused
    assert!(refusal(&["service"]).is_some() && refusal(&["pair"]).is_some());
}

/// [phase5:80], V§6.1.2: `session list` and `auth list` get `--standalone` where OC-PARSE P12 accepts it; `machine`
/// refuses it (exit 1), so zygo refuses the group as it refuses `service`.
#[test]
fn group_commands_follow_the_oc_parse_record() {
    let fx = fx();
    for group in ["session", "auth"] {
        assert_eq!(refusal(&[group, "list"]), None, "{group}");
        let (argv, _) = built(&fx, &[group, "list"], false);
        assert_eq!(argv, [group, "--standalone", "list"], "{group}");
    }
    for args in [&["machine", "list"][..], &["machine"], &["machine", "--standalone", "list"]] {
        let line = refusal(args).unwrap_or_else(|| panic!("{args:?} is not refused"));
        assert_eq!(line, "opencode machine manages the shared OpenCode service; run it without zygo", "{args:?}");
    }
}

/// The driver: a stub `@opencode/plugin` package, a stub `ctx` with an event feed, a fake clock (no timer runs), and
/// a recording stub `zygo` that writes the stdin of each `workspace` call.
const DRIVER: &str = r##"import { readFileSync, existsSync } from "node:fs";
import plugin from "./plugin/index.js";
let clock = 1000;
Object.defineProperty(globalThis, "performance", { value: { now: () => clock }, configurable: true, writable: true });
globalThis.setTimeout = () => 1;
globalThis.clearTimeout = () => {};
const queue = [];
let wake = () => {};
const tick = () => new Promise((r) => setImmediate(r));
const ctx = {
  location: { directory: "/r", project: { id: "p", directory: "/r" } },
  tool: { hook: async () => {} },
  session: { hook: async () => {}, synthetic: async () => ({ id: "m" }) },
  event: {
    subscribe: async function* ({ signal } = {}) {
      while (!(signal && signal.aborted)) {
        if (queue.length > 0) { yield queue.shift(); continue; }
        await new Promise((r) => (wake = r));
      }
    },
  },
};
const stop = await plugin.setup(ctx);
for (const e of JSON.parse(readFileSync("events.json", "utf8"))) {
  queue.push(e);
  wake();
  for (let i = 0; i < 6; i++) await tick();
}
const lines = () => (existsSync("payloads.jsonl") ? readFileSync("payloads.jsonl", "utf8").split("\n").filter(Boolean).length : 0);
const end = Date.now() + 5000;
while (lines() < Number(process.env.EXPECT) && Date.now() < end) await new Promise((r) => setImmediate(r));
const out = existsSync("payloads.jsonl") ? readFileSync("payloads.jsonl", "utf8") : "";
console.log(JSON.stringify(out.split("\n").filter(Boolean).map((l) => JSON.parse(l))));
"##;

const STUB: &str = r##"#!/bin/sh
p=$(cat)
[ -n "$p" ] || p='{}'
printf '{"event":"%s","payload":%s}\n' "$6" "$p" >> "$V2_OUT/payloads.jsonl"
"##;

/// [phase5:72], V§6.4.4 "Deleted": the recorded `session.deleted` event of `events.json` (the keys `type` and
/// `data.sessionID` as OpenCode 2.4.3 sent them) makes the plugin drop that session as main.
#[cfg(unix)]
#[test]
fn the_recorded_session_deleted_event_drops_the_main_session() {
    use std::os::unix::fs::PermissionsExt;
    let recorded = fixture("events.json")["session.deleted"]["first"].clone();
    assert_eq!(recorded["type"], "session.deleted");
    let gone = recorded["data"]["sessionID"].as_str().expect("data.sessionID").to_string();
    assert_ne!(gone, "ses-keep");
    let created = |id: &str| json!({"id": format!("c-{id}"), "created": 0, "type": "session.created", "location": {"directory": "/r"}, "data": {"sessionID": id}});
    let events = json!([created("ses-keep"), created(&gone), recorded]);

    let fx = fx();
    let dir = fx.root.join("node");
    let pkg = dir.join("node_modules/@opencode/plugin");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::create_dir_all(dir.join("plugin")).unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(pkg.join("package.json"), r#"{"name":"@opencode/plugin","type":"module","main":"index.js"}"#).unwrap();
    std::fs::write(pkg.join("index.js"), "export const Plugin = { define: (d) => d };\n").unwrap();
    let stub = fx.root.join("zygo-stub");
    std::fs::write(&stub, STUB).unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    OpenCode { zygo: stub.clone() }.build(&ctx(&fx, &[], false)).unwrap();
    let plugin = std::fs::read_to_string(fx.root.join("home/cache/sessions/S1/opencode/plugins/zygo/index.js")).unwrap();
    std::fs::write(dir.join("plugin/index.js"), plugin).unwrap();
    std::fs::write(dir.join("driver.mjs"), DRIVER).unwrap();
    std::fs::write(dir.join("events.json"), events.to_string()).unwrap();
    let out = std::process::Command::new("node")
        .arg("driver.mjs")
        .current_dir(&dir)
        .env("ZYGO_WORKSPACE", "0123456789abcdef")
        .env("V2_OUT", &dir)
        .env("EXPECT", "4")
        .output()
        .unwrap();
    assert!(out.status.success(), "node: {}", String::from_utf8_lossy(&out.stderr));
    let calls: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap();
    let ids: Vec<(String, Value)> = calls
        .iter()
        .filter(|c| c["event"] == "session")
        .map(|c| (c["event"].to_string(), c["payload"].get("sessionID").cloned().unwrap_or(Value::Null)))
        .collect();
    let ids: Vec<Value> = ids.into_iter().map(|(_, id)| id).collect();
    // setup (no id), the first session, the second session (the newest top session), then the recorded delete: back to the first
    assert_eq!(ids, [Value::Null, json!("ses-keep"), json!(gone), json!("ses-keep")], "{calls:?}");
}
