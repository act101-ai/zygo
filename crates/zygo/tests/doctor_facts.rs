//! Each `zygo doctor` line and each launch notice tells the truth about the session (node DR-1): a style line reports a
//! fault exactly when the launch refuses the style, both lines come from one decision, and a run does not panic. The
//! tests check facts (a fault or not, a key or a plugin id in a line), not the wording.
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;
use zygo::cmd::doctor::{report, Env, DOCTOR_CHECKS};
use zygo_config::keys::MemStore;
use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::module::{gate_of, order, spec_faults, Contribution, Decl, Gate, ModuleSpec, Toggle, ToggleKey, ViewUse, OPEN};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_plugins::store;
use zygo_workspace::mux::MuxError;

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// The plugin `<mk>:<name>` with a skill and the files `extra`, staged into the store of `p` and approved.
fn put(p: &Paths, mk: &str, name: &str, extra: &[(&str, &str)]) {
    let t = TempDir::new().unwrap();
    let mut files: Vec<(&str, String)> = vec![
        (".claude-plugin/plugin.json", format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)),
        ("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n".to_string()),
    ];
    files.extend(extra.iter().map(|(r, b)| (*r, b.to_string())));
    for (rel, text) in &files {
        write(t.path(), rel, text);
    }
    let copied: Vec<String> = files.iter().map(|(r, _)| r.to_string()).collect();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let staged = store::stage(&p.plugin_store, mk, t.path(), &copied, &Default::default(), deadline).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), store::PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == mk && x.plugin == name));
    m.plugins.push(staged.entry.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    let e = staged.entry;
    zygo_plugins::approve::approve_in(&p.approvals_file, &e.marketplace, &e.plugin, e.digest.as_deref().unwrap()).unwrap();
}

/// The user config `user` over a built-in layer with the marketplace blocks `marketplaces`.
fn merged(p: &Paths, user: &str, marketplaces: &str) -> Merged {
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, user).unwrap();
    let mut b = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    b.remove("marketplace");
    let t: toml::Table = marketplaces.parse().unwrap();
    b.insert("marketplace".into(), t["marketplace"].clone());
    load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: None }, b).unwrap()
}

fn never(_: &str) -> zygo::cmd::doctor::Probe {
    zygo::cmd::doctor::Probe::NotFound
}

/// The lines of `zygo doctor` as a library call, with the environment `env`.
fn doctor(p: &Paths, m: &Merged, search_path: Option<OsString>, env: &dyn Fn(&str) -> Option<OsString>) -> Vec<String> {
    let secrets = MemStore::new();
    let e = Env {
        paths: p,
        repo: None,
        search_path,
        claude_config_dir: None,
        secrets: &secrets,
        env,
        probe: &never,
        server: None,
        tmux: Err(MuxError::TimedOut),
        tty: false,
    };
    report(&e, m)
}

fn no_env(_: &str) -> Option<OsString> {
    None
}

const MK: &str =
    "[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\n[[marketplace]]\nname = \"mk2\"\nsource = \"/x/mk2\"\nref = \"v1\"\n";
const STYLE: (&str, &str) = ("output-styles/a.md", "A.\n");

fn style_lines(lines: &[String]) -> Vec<&String> {
    lines.iter().filter(|l| l.starts_with("output style")).collect()
}

/// Whether the launch refuses the style: `plugins list` ends its output with the not-applied line (PS§6.8),
/// or `resolve_output_style` emits an ignored-value warning (C2/CLAUDE.md scope rule).
fn launch_refuses(p: &Paths, m: &Merged, profile: Option<&str>, search_path: Option<&std::ffi::OsStr>) -> Option<String> {
    let prof = profile.and_then(|n| zygo_config::profile::select(m, Some(n)));
    let warnings = zygo_plugins::select::resolve_output_style(m, prof.as_ref(), Default::default()).1;
    if let Some(w) = warnings.into_iter().next() {
        return Some(w);
    }
    zygo_plugins::select::list(m, prof.as_ref(), p, search_path).into_iter().find(|l| l.contains("not applied"))
}

#[test] // [phase5:178] the duplicate-name rule: the launch delivers the first plugin of a name only
fn the_style_line_follows_the_duplicate_name_rule_of_the_launch() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    put(&p, "mk", "acme", &[STYLE]);
    put(&p, "mk2", "acme", &[STYLE]);
    let user = "[plugins]\nenable = [\"mk:acme\", \"mk2:acme\"]\noutput_style = \"mk2:acme:a\"\n";
    let m = merged(&p, user, MK);
    let refused = launch_refuses(&p, &m, None, None);
    let lines = doctor(&p, &m, None, &no_env);
    let sl = style_lines(&lines);
    assert_eq!(sl.len(), 1, "{lines:?}");
    assert!(refused.is_some(), "the launch applies the second plugin of a name");
    assert!(!sl[0].ends_with(": ok"), "doctor says ok where the launch refuses: {}", sl[0]);
    // The first plugin of the name is applied by both.
    let m = merged(&p, &user.replace("mk2:acme:a", "mk:acme:a"), MK);
    assert!(launch_refuses(&p, &m, None, None).is_none());
    let sl = doctor(&p, &m, None, &no_env);
    assert!(style_lines(&sl)[0].ends_with(": ok"), "{sl:?}");
}

#[test] // [phase5:178] the navigation choice: act-lite leaves the delivery when the user has act101
fn the_style_line_follows_the_navigation_choice_of_the_launch() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let bin = d.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    write(&bin, "nav-server", "#!/bin/sh\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(bin.join("nav-server"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    put(&p, "zygo", "act-lite", &[STYLE]);
    put(&p, "mk", "act101", &[(".mcp.json", r#"{"mcpServers":{"nav":{"command":"nav-server"}}}"#)]);
    let mks =
        "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\n[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\n";
    let user = "[plugins]\nenable = [\"zygo:act-lite\", \"mk:act101\"]\noutput_style = \"zygo:act-lite:a\"\n";
    let m = merged(&p, user, mks);
    let search = std::env::join_paths([&bin]).unwrap();
    let refused = launch_refuses(&p, &m, None, Some(&search));
    assert!(refused.is_some(), "act-lite leaves the delivery for act101");
    let lines = doctor(&p, &m, Some(search), &no_env);
    let sl = style_lines(&lines);
    assert_eq!(sl.len(), 1, "{lines:?}");
    assert!(!sl[0].ends_with(": ok"), "{}", sl[0]);
}

#[test] // [phase5:179] a profile name that needs quotes gives the key path of the launch
fn the_profile_key_of_a_style_line_is_the_key_of_the_launch() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let user = "[profile.\"a.b\"]\noutput_style = \"nonsense\"\n";
    let m = merged(&p, user, MK);
    let launch = launch_refuses(&p, &m, Some("a.b"), None).expect("the launch refuses the value");
    let key = launch.trim().strip_prefix("zygo: ").and_then(|r| r.strip_suffix(" ignored: must be a style name")).unwrap().to_string();
    assert!(key.contains("\"a.b\""), "{key}");
    let lines = doctor(&p, &m, None, &no_env);
    assert!(lines.iter().any(|l| l.contains(&key)), "{key}: {lines:?}");
}

#[test] // MK-3: the not-applied line names the plugin that zygo resolved, not the legacy id
fn the_not_applied_line_names_the_resolved_plugin() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let mks = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\n";
    let m = merged(&p, "[plugins]\noutput_style = \"act101:structured-dialog\"\n", mks);
    let line = launch_refuses(&p, &m, None, None).expect("the plugin is not delivered");
    assert!(line.contains("zygo:structured-dialog") && !line.contains("act101"), "{line}");
}

/// A session folder with a readable `view.json`.
fn session(p: &Paths) -> SessionDir {
    let sd = SessionDir::new(p.sessions_dir.join("S1"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), ..Default::default() }.save(&sd).unwrap();
    sd
}

#[test] // [phase5:143] a bad user-config key gives its fault line, and the line names the source of the preview
fn a_bad_statusline_key_is_reported_with_any_session_variable() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let m = merged(&p, "[statusline]\nicons = \"bogus\"\n", MK);
    let stale = d.path().join("no-such-session");
    let stale_s = stale.clone().into_os_string();
    let env_stale = move |n: &str| (n == "ZYGO_SESSION_DIR").then(|| stale_s.clone());
    let lines = doctor(&p, &m, None, &env_stale);
    assert!(lines.iter().any(|l| l.starts_with("statusline: icons ignored")), "{lines:?}");
    assert!(lines.iter().any(|l| l == "status line settings: user config"), "{lines:?}");
    let sd = session(&p);
    let live = sd.root.clone().into_os_string();
    let env_live = move |n: &str| (n == "ZYGO_SESSION_DIR").then(|| live.clone());
    let lines = doctor(&p, &m, None, &env_live);
    assert!(lines.iter().any(|l| l.starts_with("statusline: icons ignored")), "{lines:?}");
    assert!(lines.iter().any(|l| l == "status line settings: session"), "{lines:?}");
}

#[test] // [phase5:142] the icons line and the preview read one icon set from one source
fn the_icons_line_and_the_preview_use_the_session_icon_set() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let m = merged(&p, "[statusline]\nicons = \"nerd\"\n", MK);
    let sd = session(&p);
    Overrides { statusline: Some(json!({"icons": "plain"})), ..Default::default() }.save(&sd).unwrap();
    let live = sd.root.clone().into_os_string();
    let env = move |n: &str| (n == "ZYGO_SESSION_DIR").then(|| live.clone());
    let lines = doctor(&p, &m, None, &env);
    let icons = lines.iter().find(|l| l.starts_with("icons: ")).unwrap();
    assert!(icons.starts_with("icons: plain"), "{icons}");
    // Outside a session the user config decides.
    let lines = doctor(&p, &m, None, &no_env);
    assert!(lines.iter().find(|l| l.starts_with("icons: ")).unwrap().starts_with("icons: nerd"), "{lines:?}");
}

#[test] // [phase5:84] `update` is a declared doctor check of an always-on module
fn the_update_line_is_a_declared_check() {
    assert!(order::DOCTOR.contains(&"update"));
    let (module, gate) = gate_of(Contribution::DoctorCheck, "update").expect("declared");
    assert!(module.spec().id == "base" && matches!(module.spec().toggle, Toggle::Always), "{module:?}");
    let _: &Gate = gate;
    assert!(DOCTOR_CHECKS.iter().any(|c| c.name == "update"));
    assert_eq!(DOCTOR_CHECKS.iter().map(|c| c.name).collect::<Vec<_>>(), order::DOCTOR);
}

static TOGGLED: ModuleSpec = ModuleSpec {
    id: "plant",
    toggle: Toggle::Key(ToggleKey { key: "plant", default: true, profile: false, view: ViewUse::Replaces, session: false }),
    gate: OPEN,
    tools: &[],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[Decl { name: "plant-check", gate: OPEN }],
    config_checks: &[],
    guards: &[],
    metrics: &[],
};

static GATED: ModuleSpec = ModuleSpec {
    id: "gated",
    toggle: Toggle::Always,
    gate: Gate { also: &["results"], ..OPEN },
    tools: &[],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[],
    config_checks: &[Decl { name: "gated-check", gate: OPEN }],
    guards: &[],
    metrics: &[],
};

static ALWAYS: ModuleSpec = ModuleSpec {
    id: "always",
    toggle: Toggle::Always,
    gate: OPEN,
    tools: &[],
    hooks: &[],
    verbs: &[],
    segments: &[],
    sentences: &[],
    doctor_checks: &[Decl { name: "always-check", gate: OPEN }],
    config_checks: &[Decl { name: "always-config", gate: OPEN }],
    guards: &[],
    metrics: &[],
};

#[test] // [phase5:58] a check of a module with a toggle or a closed gate stops with the module (HC-C1)
fn spec_faults_names_a_check_that_a_toggle_or_a_gate_stops() {
    assert!(spec_faults(&[&ALWAYS]).is_empty());
    let f = spec_faults(&[&TOGGLED]);
    assert!(f.iter().any(|x| x.contains("plant-check")), "{f:?}");
    let f = spec_faults(&[&GATED]);
    assert!(f.iter().any(|x| x.contains("gated-check")), "{f:?}");
    let all: Vec<&ModuleSpec> = zygo_core::module::Module::ALL.iter().map(|m| m.spec()).collect();
    assert!(spec_faults(&all).is_empty());
}

fn zygo_in(home: &Path) -> std::process::Command {
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_zygo"));
    c.env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("XDG_CONFIG_HOME", home.join("xc"))
        .env("XDG_DATA_HOME", home.join("xd"))
        .env("XDG_CACHE_HOME", home.join("xh"))
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env("PATH", home.join("bin"))
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .current_dir(home)
        .stdin(std::process::Stdio::null());
    c
}

#[test] // MK-3: a doctor run with no built default set ends, names the fault, and runs the other checks
fn doctor_with_an_empty_plugin_folder_runs_to_its_end() {
    let d = TempDir::new().unwrap();
    std::fs::create_dir_all(d.path().join("bin")).unwrap();
    std::fs::write(d.path().join("config.toml"), "").unwrap();
    let empty = d.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let o = zygo_in(d.path()).arg("doctor").env("ZYGO_PLUGINS_DIR", &empty).output().unwrap();
    let (out, err) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(o.status.code(), Some(0), "{out}\n{err}");
    assert!(!err.contains("panicked"), "{err}");
    assert!(out.lines().any(|l| l.contains("default set") && l.contains(empty.to_str().unwrap())), "{out}");
    for pre in ["server: local mode", "icons: ", "repo policy"] {
        assert!(out.lines().any(|l| l.starts_with(pre)), "{pre}: {out}");
    }
}

#[test] // lead addition: a sync inside a session says that the running session keeps its plugins
fn a_sync_in_a_session_says_the_running_session_keeps_its_plugin_set() {
    let d = TempDir::new().unwrap();
    let p = paths(d.path());
    let sd = session(&p);
    let run = |session_dir: Option<SessionDir>| {
        let ctx = zygo::cmd::verbs::VerbCtx { slash: false, save: false, session_dir, paths: p.clone() };
        let builtin: toml::Table = toml::Table::new();
        let mut out = Vec::new();
        zygo::cmd::plugins::run_term(
            &ctx,
            &["sync".to_string()],
            None,
            Some(builtin),
            &mut std::io::Cursor::new(Vec::new()),
            &mut out,
            &zygo_plugins::sync::SyncOpts::default(),
            false,
        )
        .unwrap()
    };
    let inside = run(Some(sd));
    let outside = run(None);
    assert!(inside.lines().any(|l| l.contains("new launch")), "{inside}");
    assert!(!outside.contains("new launch"), "{outside}");
}
