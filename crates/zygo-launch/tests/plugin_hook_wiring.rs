//! The client wiring of the plugin hooks (PH§6.3 row "Hook", PH-C10): a hook of a zygo plugin of the session gets an
//! entry in the session's Claude Code `settings.json` and in the session's OpenCode plugins, written only under the
//! session folder. A session with no `plugins.json` gets the wiring of today.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_launch::client::claude_code::{shell_quote, ClaudeCode};
use zygo_launch::client::opencode::OpenCode;
use zygo_launch::client::{plugin_hooks, PluginHooks};
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, LaunchCtx, PluginValue};
use zygo_plugins::snapshot::Snapshot;
use zygo_proxy::session::{LaunchMode, SessionConfig};

struct Fx {
    _t: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    sd: SessionDir,
    paths: Paths,
}

fn fx() -> Fx {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let home = root.join("home");
    let sd = SessionDir::new(root.join("sessions").join("s1"));
    for d in [&home, &root.join("work"), &sd.root] {
        std::fs::create_dir_all(d).unwrap();
    }
    let paths = Paths {
        config_file: home.join("config.toml"),
        cache_dir: home.join("cache"),
        data_dir: home.join("data"),
        sessions_dir: root.join("sessions"),
        marketplaces_dir: home.join("cache/marketplaces"),
        plugin_store: home.join("data/plugins"),
        approvals_file: home.join("data/approvals.toml"),
        usage_db: home.join("data/usage.db"),
    };
    std::fs::write(&paths.config_file, "").unwrap();
    Fx { _t: t, root, home, sd, paths }
}

/// The built-in layer without its marketplace (no network).
fn builtin() -> toml::Table {
    let mut t = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    t.remove("marketplace");
    t
}

fn ctx(fx: &Fx, agent: &str) -> LaunchCtx {
    let cfg = Arc::new(load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, builtin()).unwrap());
    let agent = agent.parse::<Agent>().unwrap();
    let view = SessionView {
        session: "s1".into(),
        agent,
        main_role: cfg.config.main_role.clone(),
        effective_role: Some(cfg.config.main_role.clone()),
        work_units: true,
        results: true,
        compact_tool: true,
        ..Default::default()
    };
    view.save(&fx.sd).unwrap();
    let config = SessionConfig {
        main_role: cfg.config.main_role.clone(),
        roles: cfg.config.role.clone(),
        custom_roles: BTreeMap::new(),
        models: vec![],
        guards: cfg.config.guards.clone(),
    };
    let plugins = if agent.spec().id == "claude-code" {
        PluginValue::new(Snapshot { plugins: vec![], lines: vec![], details: vec![], output_style: None, work_size: None })
    } else {
        PluginValue::none()
    };
    LaunchCtx {
        agent,
        program: PathBuf::from(agent.spec().program),
        agent_version: "0.0.0".into(),
        effective_role: Some(cfg.config.main_role.clone()),
        cfg,
        profile: None,
        session: "s1".into(),
        session_dir: fx.sd.clone(),
        transport: zygo_core::Transport::Proxy,
        proxy: Some(zygo_launch::adapter::ProxyConnection {
            url: "http://127.0.0.1:4/".parse().unwrap(),
            token: ["session", "token", "w"].join("-"),
            mode: LaunchMode::Key,
        }),
        config,
        role_effort: Default::default(),
        view,
        repo: None,
        work: None,
        plugins,
        args: vec![],
        yolo: false,
        compact: None,
        cwd: fx.root.join("work"),
        repo_root: None,
        env: Env(vec![(if cfg!(windows) { "USERPROFILE" } else { "HOME" }.into(), fx.home.clone().into_os_string())]),
        paths: fx.paths.clone(),
    }
}

/// A store copy of the plugin `name` whose manifest lists `hooks`, in the session's `plugins.json`.
fn set_plugins(fx: &Fx, plugins: &[(&str, &[&str])]) {
    let mut set = ActiveSet { set_id: "set".into(), plugins: vec![], toggles: vec![] };
    for (name, hooks) in plugins {
        let store_dir = fx.home.join("data/plugins/act101").join(name).join("0.1.0");
        std::fs::create_dir_all(store_dir.join("zygo")).unwrap();
        let hooks: Vec<String> = hooks.iter().map(|h| format!("{:?}", h)).collect();
        let manifest = format!(
            "name = \"{name}\"\nversion = \"0.1.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\nhooks = [{}]\n",
            hooks.join(", ")
        );
        std::fs::write(store_dir.join("zygo/plugin.toml"), manifest).unwrap();
        set.plugins.push(ActivePlugin {
            name: name.to_string(),
            marketplace: "act101".into(),
            version: "0.1.0".into(),
            digest: "d".into(),
            interface: 1,
            toggle: None,
            store_dir,
            config: String::new(),
        });
    }
    set.save(&fx.sd).unwrap();
}

fn zygo_bin(fx: &Fx) -> PathBuf {
    fx.root.join("bin").join("zygo")
}

fn claude(fx: &Fx) -> (Value, Vec<String>) {
    let cc = ClaudeCode::new("claude", fx.root.join("managed-settings.json"), zygo_bin(fx));
    let spec = cc.build(&ctx(fx, "claude-code")).unwrap();
    let settings: Value = serde_json::from_slice(&std::fs::read(fx.sd.settings_json()).unwrap()).unwrap();
    (settings, spec.log)
}

/// The commands of the `hooks` entries of `event`, each with its matcher.
fn commands(settings: &Value, event: &str) -> Vec<(Option<String>, String)> {
    settings["hooks"][event]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| (e["matcher"].as_str().map(String::from), e["hooks"][0]["command"].as_str().unwrap().to_string()))
        .collect()
}

/// Every file under `dir`, relative.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.strip_prefix(dir).unwrap().to_path_buf());
            }
        }
    }
    out.sort();
    out
}

#[test] // PH§6.3: the plugin hook names of a session; a core hook name and a name that is not plain get no entry
fn plugin_hooks_lists_the_new_plain_names_of_the_session() {
    let fx = fx();
    assert_eq!(plugin_hooks(&fx.sd), PluginHooks::default());
    set_plugins(&fx, &[("a", &["stop-rule", "work", "a;b"]), ("b", &["stop-rule", "edit-check"])]);
    let got = plugin_hooks(&fx.sd);
    assert_eq!(got.names, ["stop-rule", "edit-check"]);
    assert_eq!(got.log, ["plugin act101:a: hook a;b: not a plain name; no client entry"]);
}

#[test] // PH§6.3, PH-C10: each plugin hook name gets an entry on each event of the session's settings.json
fn a_plugin_hook_gets_an_entry_on_each_event_of_the_claude_code_settings() {
    let fx = fx();
    let (before, _) = claude(&fx);
    set_plugins(&fx, &[("a", &["stop-rule", "work", "a;b"])]);
    let (after, log) = claude(&fx);
    let z = shell_quote(&zygo_bin(&fx));
    let rule = format!("{z} hook stop-rule");
    let events = [
        ("Stop", false),
        ("StopFailure", false),
        ("SessionEnd", false),
        ("PostToolUseFailure", true),
        ("SubagentStop", false),
        ("PreToolUse", true),
        ("PostToolUse", true),
        ("SessionStart", false),
        ("UserPromptSubmit", false),
        ("SubagentStart", false),
        ("PreCompact", false),
    ];
    for (event, matcher) in events {
        let mut want = commands(&before, event);
        want.push((matcher.then(|| "*".to_string()), rule.clone()));
        assert_eq!(commands(&after, event), want, "{event}");
    }
    let keys = |s: &Value| s["hooks"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&after).len(), events.len(), "{:?}", keys(&after));
    // The core hook name `work` rides the core entries: no entry of its own.
    let work = |s: &Value| s["hooks"].to_string().matches("hook work").count();
    assert_eq!(work(&after), work(&before));
    assert!(log.contains(&"plugin act101:a: hook a;b: not a plain name; no client entry".to_string()), "{log:?}");
    // Everything but the hooks is the same.
    let (mut b, mut a) = (before.clone(), after.clone());
    b.as_object_mut().unwrap().remove("hooks");
    a.as_object_mut().unwrap().remove("hooks");
    assert_eq!(a, b);
    // PH-C10: nothing in the home folder.
    assert!(!fx.home.join(".claude").exists());
}

fn opencode(fx: &Fx) -> Value {
    let spec = OpenCode::new(zygo_bin(fx)).build(&ctx(fx, "opencode")).unwrap();
    let (_, text) = spec.env.iter().find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT").expect("OPENCODE_CONFIG_CONTENT");
    serde_json::from_str(text).unwrap()
}

#[test] // PH§6.3, PH-C10: the plugin hooks get an OpenCode plugin of their own, after the zygo plugin
fn a_plugin_hook_gets_an_entry_in_the_opencode_plugins() {
    let fx = fx();
    let dir = fx.sd.root.join("opencode");
    let before = opencode(&fx);
    assert_eq!(before["plugins"], serde_json::json!([dir.join("plugins/zygo").to_string_lossy()]));
    assert!(!dir.join("plugins/zygo-hooks").exists());
    let zygo_text = std::fs::read(dir.join("plugins/zygo/index.js")).unwrap();

    set_plugins(&fx, &[("a", &["stop-rule", "work"]), ("b", &["edit-check"])]);
    let after = opencode(&fx);
    let hooks_dir = dir.join("plugins/zygo-hooks");
    assert_eq!(after["plugins"], serde_json::json!([dir.join("plugins/zygo").to_string_lossy(), hooks_dir.to_string_lossy()]));
    let text = std::fs::read_to_string(hooks_dir.join("index.js")).unwrap();
    assert!(text.contains("const HOOKS = [\"stop-rule\",\"edit-check\"];"), "{text}");
    assert!(text.contains(&format!("const ZYGO = {};", serde_json::to_string(&zygo_bin(&fx).to_string_lossy()).unwrap())));
    assert!(!text.contains("__ZYGO_"));
    for point in ["\"execute.before\"", "\"execute.after\"", "\"prompt\"", "\"compaction\""] {
        assert!(text.contains(point), "{point}");
    }
    // The zygo plugin is the plugin of today.
    assert_eq!(std::fs::read(dir.join("plugins/zygo/index.js")).unwrap(), zygo_text);
    // PH-C10: written only under the session folder; nothing in the user's OpenCode config.
    assert!(!fx.home.join(".config").exists());
    assert_eq!(files_under(&hooks_dir), [PathBuf::from("index.js")]);
}
