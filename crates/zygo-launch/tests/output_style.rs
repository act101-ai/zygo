// PS§6.5, PS§13 item 14: the output styles of a plugin at launch. OpenCode reads no style file, so its delivery writes
// no file of `output-styles/`. No process-environment change, no network.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_launch::client::opencode::OpenCode;
use zygo_launch::env::Env;
use zygo_launch::{AgentAdapter, LaunchCtx, PluginValue};
use zygo_plugins::select::PluginId;
use zygo_plugins::snapshot::{Delivered, DeliveredPlugin};
use zygo_plugins::store;
use zygo_proxy::session::SessionConfig;

// The harness below is the one of `tests/opencode.rs`.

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

// The built-in layer without its marketplace (no network).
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
        token: format!("tok-{}", 42),
        session_dir: sd,
        proxy_url: "http://127.0.0.1:4/".parse().unwrap(),
        config,
        view: v,
        effective_role: Some("lead".into()),
        repo: None,
        work: None,
        plugins: PluginValue::none(),
        args: vec![],
        passthrough: false,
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

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn put_plugin(store: &Path, mk: &str, name: &str, files: &[(&str, &str)]) -> DeliveredPlugin {
    let t = tempfile::tempdir().unwrap();
    let manifest = format!(r#"{{"name":"{name}","version":"1.0.0"}}"#);
    let mut all: Vec<(&str, String)> = files.iter().map(|(r, c)| (*r, c.to_string())).collect();
    all.push((".claude-plugin/plugin.json", manifest));
    for (rel, text) in &all {
        let p = rel.split('/').fold(t.path().to_path_buf(), |p, s| p.join(s));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let copied: Vec<String> = all.iter().map(|(r, _)| r.to_string()).collect();
    let staged = store::stage(store, mk, t.path(), &copied, &Default::default(), deadline()).unwrap();
    store::swap_in(store, &staged).unwrap();
    DeliveredPlugin { id: PluginId { marketplace: mk.into(), plugin: name.into() }, dir: store::entry_dir(store, &staged.entry), entry: staged.entry }
}

fn delivered(store: &Path, plugins: Vec<DeliveredPlugin>) -> Delivered {
    Delivered { plugins, lines: vec![], details: vec![], choice: None, lock: store::lock_until(store, false, deadline()).unwrap().unwrap() }
}

// Each path under `dir` (files and folders), with no symlink followed.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            out.extend(walk(&p));
        }
        out.push(p);
    }
    out
}

#[test]
fn no_style_file_in_the_opencode_session_folder() {
    for version in ["1.18.16", "2.4.3"] {
        let fx = fx();
        let acme = put_plugin(
            &fx.paths.plugin_store,
            "mk",
            "acme",
            &[
                ("skills/review/SKILL.md", "---\nname: review\ndescription: d\n---\nbody\n"),
                ("output-styles/a.md", "Be short.\n"),
                ("output-styles/sub/f.md", "---\nforce-for-plugin: true\n---\nBe forced.\n"),
            ],
        );
        assert!(acme.entry.files.contains_key("output-styles/a.md"), "{version}");
        let d = delivered(&fx.paths.plugin_store, vec![acme]);
        let c = ctx(&fx, |c| {
            c.plugins = PluginValue::new(d);
            c.agent_version = version.into();
        });
        OpenCode { zygo: PathBuf::from("/opt/zy go/zygo") }.build(&c).unwrap();
        let root = &c.session_dir.root;
        // A positive control: the delivery ran and wrote the skill.
        assert!(root.join("opencode/skills/acme-review/SKILL.md").is_file(), "{version}");
        let styled: Vec<PathBuf> =
            walk(root).into_iter().filter(|p| p.strip_prefix(root).unwrap().components().any(|c| c.as_os_str() == "output-styles")).collect();
        assert!(styled.is_empty(), "{version}: {styled:?}");
    }
}
