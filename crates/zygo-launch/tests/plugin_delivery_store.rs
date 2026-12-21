//! K§6.1.3 `deliver_plugins` with a populated plugin store (CC-9 review round 1, F1): a synced `zygo` marketplace
//! with `act-lite` (an MCP server, a command, an agent; its code approved) and `demo` (a skill, a command). Each
//! expected value is the output of the CC-9 parent (`2881a85e`), whose launcher delivered the plugins itself
//! (`launcher.rs:620`-`:645` there). No sleeps: the sync budget and the lock deadlines are wide or already passed.
use std::any::Any;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::Agent;
use zygo_launch::client::adapter_for;
use zygo_launch::PluginRequest;
use zygo_plugins::select::{selection, Selection};
use zygo_plugins::snapshot::{Delivered, Snapshot};
use zygo_plugins::store::lock_until;
use zygo_plugins::sync::{sync_with, SyncOpts};

const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

struct Fx {
    _t: tempfile::TempDir,
    root: PathBuf,
    paths: Paths,
    sel: Selection,
    /// A folder with an `act-lite` program.
    bin: PathBuf,
    /// A folder with an `act` program (the command of the `act101` plugin's MCP server; NP-1) when the marketplace
    /// holds `act101`; else an empty folder.
    act_bin: PathBuf,
    /// A folder with no program.
    empty: PathBuf,
}

/// A stub program: a symbolic link to the test binary (a copy only where the platform has no link).
fn stub_program(to: &std::path::Path) {
    let me = std::env::current_exe().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&me, to).unwrap();
    #[cfg(not(unix))]
    std::fs::copy(&me, to).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git on PATH");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write(p: &Path, bytes: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// The `zygo` marketplace synced into the store, `act-lite`'s code approved, and an `act-lite` program in `bin`.
fn fixture() -> Fx {
    fixture_with(false, "\"act-lite\", \"demo\"")
}

/// A local marketplace repository `dir` named `name`, tagged `v1.0.0`; `entries` are the manifest plugin entries.
fn market(dir: &Path, name: &str, entries: &str) {
    write(&dir.join(".claude-plugin/marketplace.json"), &format!(r#"{{"name":"{name}","owner":{{"name":"Owner"}},"plugins":[{entries}]}}"#));
}

fn commit_tag(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "first"]);
    git(dir, &["tag", "v1.0.0"]);
}

/// [`fixture`], with `default_on` (the inside of the TOML array) as `default_on` of the marketplaces; with `act101`, a
/// second marketplace `act101` (the legacy name, MK§6.8) holds the plugin `act101` (an MCP server `act101` with the
/// command `act`, a skill), its code approved. `act-lite` and `demo` are of the marketplace `zygo`.
fn fixture_with(act101: bool, default_on: &str) -> Fx {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().to_path_buf();
    let m = root.join("zygo");
    market(
        &m,
        "zygo",
        r#"{"name":"act-lite","source":"./plugins/act-lite","description":"Demo","version":"1.2.3"},{"name":"demo","source":"./plugins/demo","description":"Demo","version":"1.0.0"}"#,
    );
    let a = root.join("act101");
    if act101 {
        market(&a, "act101", r#"{"name":"act101","source":"./plugins/act101","description":"Demo","version":"2.0.0"}"#);
        write(
            &a.join("plugins/act101/.claude-plugin/plugin.json"),
            r#"{"name":"act101","version":"2.0.0","description":"Demo plugin","license":"MIT"}"#,
        );
        write(&a.join("plugins/act101/.mcp.json"), r#"{"mcpServers":{"act101":{"command":"act","args":["mcp","serve"]}}}"#);
        write(&a.join("plugins/act101/skills/explore/SKILL.md"), "---\nname: explore\ndescription: Explores\n---\nExplore.\n");
        commit_tag(&a);
    }
    write(
        &m.join("plugins/act-lite/.claude-plugin/plugin.json"),
        r#"{"name":"act-lite","version":"1.2.3","description":"Demo plugin","license":"MIT"}"#,
    );
    write(&m.join("plugins/act-lite/.mcp.json"), r#"{"mcpServers":{"act-lite":{"command":"act-lite","args":["mcp","serve"]}}}"#);
    write(&m.join("plugins/act-lite/commands/nav.md"), "---\ndescription: Navigate\n---\nNavigate.\n");
    write(&m.join("plugins/act-lite/agents/navigator.md"), "---\nname: navigator\ndescription: Navigates\n---\nNavigate.\n");
    write(&m.join("plugins/demo/.claude-plugin/plugin.json"), r#"{"name":"demo","version":"1.0.0","description":"Demo plugin","license":"MIT"}"#);
    write(&m.join("plugins/demo/skills/hello/SKILL.md"), "---\nname: hello\ndescription: Says hello\n---\nSay hello.\n");
    write(&m.join("plugins/demo/commands/go.md"), "---\ndescription: Go\n---\nGo.\n");
    commit_tag(&m);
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
    let src = toml::Value::String(m.display().to_string());
    let on = |names: &[&str]| -> String {
        names.iter().filter(|n| default_on.contains(&format!("\"{n}\""))).map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ")
    };
    let mut config = format!("[[marketplace]]\nname = \"zygo\"\nsource = {src}\nref = \"v1.0.0\"\ndefault_on = [{}]\n", on(&["act-lite", "demo"]));
    if act101 {
        let asrc = toml::Value::String(a.display().to_string());
        config.push_str(&format!("[[marketplace]]\nname = \"act101\"\nsource = {asrc}\nref = \"v1.0.0\"\ndefault_on = [{}]\n", on(&["act101"])));
    }
    write(&paths.config_file, &config);
    let cfg: Merged = load_with_builtin(&LoadContext { paths: paths.clone(), repo: None, team: None }, toml::Table::new()).unwrap();
    let empty_cfg = root.join("empty-gitconfig");
    write(&empty_cfg, "");
    let wide = Duration::from_secs(3600);
    let opts = SyncOpts { per_marketplace: wide, git_config_global: Some(empty_cfg), ..Default::default() };
    let rep = sync_with(&cfg, &paths, wide, &opts);
    assert!(rep.failures.is_empty(), "{:?}", rep.failures);
    let st = zygo_plugins::store::state(&paths.plugin_store);
    // The code of each navigation plugin that `default_on` names (so the store holds it) is approved.
    for name in ["act-lite", "act101"].into_iter().filter(|n| default_on.contains(&format!("\"{n}\""))) {
        let p = st.plugins.iter().find(|p| p.entry.plugin == name).unwrap_or_else(|| panic!("synced: {:?}", rep.lines));
        let digest = p.entry.digest.clone().unwrap_or_else(|| panic!("{name} has code"));
        zygo_plugins::approve::approve_in(&paths.approvals_file, &p.entry.marketplace, name, &digest).unwrap();
    }
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    stub_program(&bin.join(format!("act-lite{}", std::env::consts::EXE_SUFFIX)));
    let act_bin = root.join("act-bin");
    std::fs::create_dir_all(&act_bin).unwrap();
    if act101 {
        stub_program(&act_bin.join(format!("act{}", std::env::consts::EXE_SUFFIX)));
    }
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let sel = selection(&cfg, None);
    Fx { _t: t, root, paths, sel, bin, act_bin, empty }
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

/// One delivery: the plugin ids (a snapshot plugin with its skills, agents, commands and MCP servers), the launch
/// lines, the navigation flag, and the delivered value (kept alive by the caller).
struct Out {
    plugins: Vec<String>,
    lines: Vec<String>,
    navigation: bool,
    /// The delivered navigation plugin (NP§6.3).
    navigation_plugin: Option<&'static str>,
    value: Box<dyn Any>,
}

fn session(fx: &Fx) -> SessionDir {
    let sd = SessionDir::new(fx.root.join("session"));
    sd.create().unwrap();
    sd
}

/// Whether an exclusive store lock is free now (one try, no wait).
fn store_lock_free(fx: &Fx) -> bool {
    lock_until(&fx.paths.plugin_store, true, Instant::now()).unwrap().is_some()
}

/// The delivery of the client `id` by its adapter (`AgentAdapter::deliver_plugins`), with `search` as the launch
/// `PATH`.
fn deliver(fx: &Fx, id: &str, sd: &SessionDir, search: &Path) -> Out {
    let a = adapter_for(id.parse::<Agent>().unwrap(), fx.root.join("zygo"));
    let req =
        PluginRequest { paths: &fx.paths, session_dir: sd, selection: &fx.sel, search: Some(search.as_os_str()), deadline: far(), work_size: None };
    let d = a.deliver_plugins(&req);
    let plugins = match (d.value.get::<Snapshot>(), d.value.get::<Delivered>()) {
        (Some(s), _) => snapshot_ids(s),
        (None, Some(x)) => delivered_ids(x),
        (None, None) => vec![],
    };
    Out { plugins, lines: d.lines, navigation: d.navigation, navigation_plugin: d.navigation_plugin, value: Box::new(d.value) }
}

fn snapshot_ids(s: &Snapshot) -> Vec<String> {
    s.plugins
        .iter()
        .map(|p| format!("{}:{} skills={:?} agents={:?} commands={:?} mcp={:?}", p.marketplace, p.name, p.skills, p.agents, p.commands, p.mcp))
        .collect()
}

fn delivered_ids(d: &Delivered) -> Vec<String> {
    d.plugins.iter().map(|p| p.id.to_string()).collect()
}

/// The `act-lite` and `demo` rows of the parent's snapshot (the binary writes no plugin of its own: the client plugin
/// `zygo` is a marketplace plugin, MK§6.7).
const SNAPSHOT_ON: [&str; 2] = [
    r#"zygo:act-lite skills=[] agents=["navigator"] commands=["nav"] mcp=["act-lite"]"#,
    r#"zygo:demo skills=["hello"] agents=[] commands=["go"] mcp=[]"#,
];

const SNAPSHOT_OFF: [&str; 2] =
    [r#"zygo:act-lite skills=[] agents=["navigator"] commands=["nav"] mcp=[]"#, r#"zygo:demo skills=["hello"] agents=[] commands=["go"] mcp=[]"#];

const STORE_PLUGINS: [&str; 2] = ["zygo:act-lite", "zygo:demo"];

#[test] // K§6.1.3, K-D3: Claude Code's delivery with act-lite on the launch PATH
fn claude_code_delivers_the_base_snapshot_and_turns_navigation_on() {
    let fx = fixture();
    let sd = session(&fx);
    let o = deliver(&fx, "claude-code", &sd, &fx.bin);
    assert_eq!(o.plugins, SNAPSHOT_ON);
    assert_eq!(o.lines, Vec::<String>::new());
    assert!(o.navigation);
}

#[test] // K§6.1.3, K-D3: without act-lite on the launch PATH the MCP server is dropped and navigation is off
fn claude_code_without_act_lite_on_path_delivers_the_base_snapshot_without_navigation() {
    let fx = fixture();
    let sd = session(&fx);
    let o = deliver(&fx, "claude-code", &sd, &fx.empty);
    assert_eq!(o.plugins, SNAPSHOT_OFF);
    assert_eq!(o.lines, ["plugin zygo:act-lite: act-lite not found"]);
    assert!(!o.navigation);
}

#[test] // K§6.1.3, K-D3: OpenCode's delivery with act-lite on the launch PATH
fn opencode_delivers_the_base_store_plugins_and_turns_navigation_on() {
    let fx = fixture();
    let sd = session(&fx);
    let o = deliver(&fx, "opencode", &sd, &fx.bin);
    assert_eq!(o.plugins, STORE_PLUGINS);
    assert_eq!(o.lines, Vec::<String>::new());
    assert!(o.navigation);
}

#[test] // K§6.1.3, K-D3: OpenCode delivers the same plugins without act-lite on the launch PATH; navigation is off
fn opencode_without_act_lite_on_path_delivers_the_base_store_plugins_without_navigation() {
    let fx = fixture();
    let sd = session(&fx);
    let o = deliver(&fx, "opencode", &sd, &fx.empty);
    assert_eq!(o.plugins, STORE_PLUGINS);
    assert_eq!(o.lines, Vec::<String>::new());
    assert!(!o.navigation);
}

#[test] // K§6.1.3: the OpenCode value holds the shared store lock until it is dropped; the snapshot holds none
fn the_opencode_value_holds_the_store_lock_until_it_is_dropped() {
    let fx = fixture();
    let sd = session(&fx);
    assert!(store_lock_free(&fx));
    let o = deliver(&fx, "opencode", &sd, &fx.bin);
    assert_eq!(o.plugins, STORE_PLUGINS);
    assert!(!store_lock_free(&fx), "the delivered value is alive: the exclusive store lock must be refused");
    drop(o);
    assert!(store_lock_free(&fx));
    let o = deliver(&fx, "claude-code", &sd, &fx.bin);
    assert!(store_lock_free(&fx), "the snapshot is a copy: it holds no store lock");
    drop(o.value);
}

// ---- NP-1: the delivered navigation plugin (navigation plugin choice design NP§5, NP§6.3; NP§13 items 4 and 5) ----

const CLIENTS: [&str; 2] = ["claude-code", "opencode"];

/// The plugin ids of a delivery without the snapshot detail (`act101:act101`, not its skills and servers).
fn ids(o: &Out) -> Vec<&str> {
    o.plugins.iter().map(|p| p.split(' ').next().unwrap()).collect()
}

#[test]
fn np_nav_plugins_are_the_act_lite_id_and_the_act101_name() {
    assert_eq!(zygo_plugins::select::NAV_PLUGINS, (("zygo", "act-lite"), "act101"));
}

#[test] // NP§13 item 5
fn np_nav_act_lite_store_names_act_lite() {
    let fx = fixture();
    let sd = session(&fx);
    for id in CLIENTS {
        let o = deliver(&fx, id, &sd, &fx.bin);
        assert!(o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, Some("act-lite"), "{id}");
        drop(o);
        let o = deliver(&fx, id, &sd, &fx.empty);
        assert!(!o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, None, "{id}");
    }
}

#[test] // NP§13 item 4
fn np_nav_act101_store_names_act101() {
    let fx = fixture_with(true, "\"act101\", \"demo\"");
    let sd = session(&fx);
    for id in CLIENTS {
        let o = deliver(&fx, id, &sd, &fx.act_bin);
        assert!(o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, Some("act101"), "{id}");
        assert!(ids(&o).contains(&"act101:act101"), "{id}: {:?}", o.plugins);
        assert!(!ids(&o).contains(&"zygo:act-lite"), "{id}: {:?}", o.plugins);
        drop(o);
        let o = deliver(&fx, id, &sd, &fx.empty);
        assert!(!o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, None, "{id}");
    }
}

#[test] // NP§5: the order of NAV_PLUGINS decides, not the order of the delivered set (where act-lite sorts first)
fn np_nav_both_delivered_names_act101_first() {
    let fx = fixture_with(true, "\"act-lite\", \"act101\", \"demo\"");
    let sd = session(&fx);
    let both = PathBuf::from(std::env::join_paths([&fx.bin, &fx.act_bin]).unwrap());
    for id in CLIENTS {
        let o = deliver(&fx, id, &sd, &both);
        assert!(ids(&o).contains(&"act101:act101") && !ids(&o).contains(&"zygo:act-lite"), "{id}: {:?}", o.plugins);
        assert!(o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, Some("act101"), "{id}");
    }
}

// ---- NP-2: the navigation plugin choice (navigation plugin choice design NP§6.1, NP§6.2; NP§13 items 7 to 10; NP-C1) ----

const LINE_A: &str = "plugin zygo:act-lite: left out; act101:act101 is the navigation plugin";

fn line_b(cmd: &str) -> String {
    format!("plugin act101:act101: left out, {cmd} not found; zygo:act-lite is the navigation plugin")
}

/// The `act101` store with both navigation plugins, both approved.
fn both_fixture() -> Fx {
    fixture_with(true, "\"act-lite\", \"act101\", \"demo\"")
}

/// The lines of the delivered value: for OpenCode the `lines` of its `Delivered`, which the OpenCode build prints; for
/// Claude Code the launch lines.
fn delivered_lines(o: &Out) -> Vec<String> {
    match o.value.downcast_ref::<zygo_launch::PluginValue>().and_then(|v| v.get::<Delivered>()) {
        Some(d) => d.lines.clone(),
        None => o.lines.clone(),
    }
}

/// Each launch prints `want` once: Claude Code as its launch lines, OpenCode from its delivered value.
fn assert_printed_once(id: &str, o: &Out, want: &[String]) {
    if id == "claude-code" {
        assert_eq!(o.lines, want, "{id}");
    } else {
        assert!(o.lines.is_empty(), "{id}: {:?}", o.lines);
    }
    assert_eq!(delivered_lines(o), want, "{id}");
}

/// Items 7 and 8: act101 with its server, act-lite left out, line A.
fn assert_act101_and_line_a(search: &[&Path], fx: &Fx) {
    let sd = session(fx);
    let path = PathBuf::from(std::env::join_paths(search).unwrap());
    for id in CLIENTS {
        let o = deliver(fx, id, &sd, &path);
        assert!(ids(&o).contains(&"act101:act101"), "{id}: {:?}", o.plugins);
        assert!(!ids(&o).contains(&"zygo:act-lite"), "{id}: {:?}", o.plugins);
        assert!(o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, Some("act101"), "{id}");
        assert_printed_once(id, &o, &[LINE_A.to_string()]);
        if id == "claude-code" {
            assert!(!fx.root.join("session/plugins/act-lite").exists(), "{id}");
        }
    }
}

#[test] // NP§13 item 7
fn np_choice_each_client_gets_act101_and_line_a() {
    let fx = both_fixture();
    assert_act101_and_line_a(&[&fx.bin, &fx.act_bin], &fx);
}

#[test] // NP§13 item 8
fn np_choice_each_client_without_act_lite_program_gets_act101() {
    let fx = both_fixture();
    assert_act101_and_line_a(&[&fx.act_bin], &fx);
}

#[test] // NP§13 item 9
fn np_choice_each_client_without_act_gets_act_lite_and_line_b() {
    let fx = both_fixture();
    let sd = session(&fx);
    for id in CLIENTS {
        let o = deliver(&fx, id, &sd, &fx.bin);
        assert!(ids(&o).contains(&"zygo:act-lite"), "{id}: {:?}", o.plugins);
        assert!(!ids(&o).contains(&"act101:act101"), "{id}: {:?}", o.plugins);
        assert!(o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, Some("act-lite"), "{id}");
        assert_printed_once(id, &o, &[line_b("act")]);
    }
}

#[test] // NP§13 item 10
fn np_choice_each_client_without_either_program_has_no_navigation() {
    let fx = both_fixture();
    let sd = session(&fx);
    for id in CLIENTS {
        let o = deliver(&fx, id, &sd, &fx.empty);
        assert!(ids(&o).contains(&"zygo:act-lite"), "{id}: {:?}", o.plugins);
        assert!(!ids(&o).contains(&"act101:act101"), "{id}: {:?}", o.plugins);
        assert!(!o.navigation, "{id}");
        assert_eq!(o.navigation_plugin, None, "{id}");
        let missing = "plugin zygo:act-lite: act-lite not found".to_string();
        if id == "claude-code" {
            assert_printed_once(id, &o, &[line_b("act"), missing]);
        } else {
            // The delivered value holds the choice line; the missing-command line comes from the build
            // (`install_plugin`), which prints both, in this order.
            assert_printed_once(id, &o, &[line_b("act")]);
            let lines = opencode_build_lines(&fx, o, &fx.empty);
            let plugin_lines: Vec<&String> = lines.iter().filter(|l| l.starts_with("plugin ")).collect();
            assert_eq!(plugin_lines, [&line_b("act"), &missing], "{lines:?}");
        }
    }
}

/// The launch lines of the OpenCode build (`AgentAdapter::build`) over the delivered value of `o`, with `search` as
/// the `PATH` of the child environment.
fn opencode_build_lines(fx: &Fx, o: Out, search: &Path) -> Vec<String> {
    let plugins = *o.value.downcast::<zygo_launch::PluginValue>().expect("a plugin value");
    let cfg = std::sync::Arc::new(load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, toml::Table::new()).unwrap());
    let sd = SessionDir::new(fx.root.join("session"));
    let view = zygo_core::session_view::SessionView {
        session: "S1".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: cfg.config.main_role.clone(),
        effective_role: Some(cfg.config.main_role.clone()),
        ..Default::default()
    };
    view.save(&sd).unwrap();
    let config = zygo_proxy::session::SessionConfig {
        main_role: cfg.config.main_role.clone(),
        roles: cfg.config.role.clone(),
        custom_roles: Default::default(),
        models: vec![],
        guards: cfg.config.guards.clone(),
    };
    let ctx = zygo_launch::LaunchCtx {
        agent: "opencode".parse::<Agent>().unwrap(),
        program: PathBuf::from("opencode"),
        agent_version: "1.18.16".into(),
        profile: None,
        session: "S1".into(),
        session_dir: sd,
        transport: zygo_core::Transport::Proxy,
        proxy: Some(zygo_launch::adapter::ProxyConnection {
            url: "http://127.0.0.1:4/".parse().unwrap(),
            token: "tok".into(),
            mode: zygo_proxy::session::LaunchMode::Key,
        }),
        config,
        role_effort: Default::default(),
        view,
        effective_role: Some(cfg.config.main_role.clone()),
        cfg,
        repo: None,
        work: None,
        plugins,
        args: vec![],
        yolo: false,
        compact: None,
        cwd: fx.root.join("work"),
        repo_root: None,
        env: zygo_launch::env::Env(vec![("HOME".into(), fx.root.join("home").into_os_string()), ("PATH".into(), search.as_os_str().to_owned())]),
        paths: fx.paths.clone(),
    };
    adapter_for("opencode".parse::<Agent>().unwrap(), fx.root.join("zygo")).build(&ctx).unwrap().lines
}
