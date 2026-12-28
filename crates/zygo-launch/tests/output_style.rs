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

// ---- PS-3: `outputStyle` of the session and the not-applied lines (PS§6.6, PS§6.7; items 17-20, 28-35) ----
// The store is staged with no git (plan R12): `put_plugin`, then the manifest entry and the marketplace source.

use zygo_config::Merged;
use zygo_launch::client::claude_code::ClaudeCode;
use zygo_launch::PluginRequest;
use zygo_plugins::select::selection;
use zygo_plugins::store::{PinEntry, StoredEntry};

const MK: &str = "[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\n";
const ACT: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const SKILL: (&str, &str) = ("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n");
const SD_APPROVAL: &str = "plugin zygo:structured-dialog: code needs approval; run zygo plugins approve zygo:structured-dialog";

static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// `put_plugin` with a skill and `styles`, recorded in the store manifest with the source `/x/<mk>`.
fn add(fx: &Fx, mk: &str, name: &str, styles: &[(&str, &str)]) -> StoredEntry {
    let mut files = vec![SKILL];
    files.extend_from_slice(styles);
    let e = put_plugin(&fx.paths.plugin_store, mk, name, &files).entry;
    let mut m = store::read_manifest(&fx.paths.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e.clone());
    store::write_manifest(&fx.paths.plugin_store, &m).unwrap();
    e
}

fn approve(fx: &Fx, e: &StoredEntry) {
    zygo_plugins::approve::approve_in(&fx.paths.approvals_file, &e.marketplace, &e.plugin, e.digest.as_deref().unwrap()).unwrap();
}

/// The user config `user` over the built-in layer with the marketplace blocks `builtin_mk` (or none).
fn merged(fx: &Fx, user: &str, builtin_mk: &str) -> Merged {
    std::fs::write(&fx.paths.config_file, user).unwrap();
    let mut b = builtin();
    if !builtin_mk.is_empty() {
        let t: toml::Table = builtin_mk.parse().unwrap();
        b.insert("marketplace".into(), t["marketplace"].clone());
    }
    load_with_builtin(&LoadContext { paths: fx.paths.clone(), repo: None, team: None }, b).unwrap()
}

struct Out {
    lines: Vec<String>,
    settings: Option<serde_json::Value>,
    session: PathBuf,
    env: Vec<(String, String)>,
    resolved: Option<zygo_plugins::style::ResolvedStyle>,
}

impl Out {
    fn style(&self) -> Option<&str> {
        self.settings.as_ref().and_then(|s| s.get("outputStyle")).and_then(|v| v.as_str())
    }
    fn style_lines(&self) -> Vec<&String> {
        self.lines.iter().filter(|l| l.starts_with("output style")).collect()
    }
}

struct Launch<'a> {
    agent: &'a str,
    user: String,
    builtin_mk: &'a str,
    profile: Option<&'a str>,
    args: Vec<String>,
    /// The launch is in login mode (A§5.4).
    login: bool,
}

fn cc(user: &str) -> Launch<'static> {
    Launch { agent: "claude-code", user: user.to_string(), builtin_mk: "", profile: None, args: vec![], login: false }
}

/// The selection, the adapter's delivery and `build`, as the launcher runs them, in a new session folder.
fn launch(fx: &Fx, l: Launch<'_>) -> Out {
    let cfg = merged(fx, &l.user, l.builtin_mk);
    let p = zygo_config::profile::select(&cfg, l.profile);
    let sel = selection(&cfg, p.as_ref());
    let sd = SessionDir::new(fx.paths.sessions_dir.join(format!("L{}", RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst))));
    sd.create().unwrap();
    let agent = l.agent.parse::<Agent>().unwrap();
    let mut v = view();
    v.agent = agent;
    v.save(&sd).unwrap();
    let req = PluginRequest { paths: &fx.paths, session_dir: &sd, selection: &sel, search: None, deadline: deadline(), work_size: None };
    let claude = ClaudeCode::new("claude", fx.root.join("managed-settings.json"), fx.root.join("bin").join("zygo"));
    let open = OpenCode { zygo: PathBuf::from("/opt/zy go/zygo") };
    let delivery = if l.agent == "claude-code" { claude.deliver_plugins(&req) } else { open.deliver_plugins(&req) };
    let session = sd.root.clone();
    let resolved = delivery.value.resolved_style().cloned();
    let c = ctx(fx, |c| {
        c.agent = agent;
        c.program = PathBuf::from(if l.agent == "claude-code" { "claude" } else { "opencode" });
        c.agent_version = if l.agent == "claude-code" { "2.1.332".into() } else { "2.4.3".into() };
        c.cfg = Arc::new(cfg);
        c.profile = p;
        c.session_dir = sd;
        c.view = v;
        c.plugins = delivery.value;
        c.args = l.args;
        if l.login {
            c.proxy.as_mut().unwrap().mode = zygo_proxy::session::LaunchMode::Login;
        }
    });
    let spec = if l.agent == "claude-code" { claude.build(&c).unwrap() } else { open.build(&c).unwrap() };
    let settings = std::fs::read(c.session_dir.settings_json()).ok().map(|b| serde_json::from_slice(&b).unwrap());
    Out { lines: delivery.lines, settings, session, env: spec.env, resolved }
}

/// Each file text under the session folder, as one string.
fn session_text(dir: &Path) -> String {
    walk(dir).into_iter().filter(|p| p.is_file()).map(|p| String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned()).collect()
}

fn acme(fx: &Fx, styles: &[(&str, &str)]) -> StoredEntry {
    let e = add(fx, "mk", "acme", styles);
    approve(fx, &e);
    e
}

const ENABLE: &str = "[plugins]\nenable = [\"mk:acme\"]\n";

#[test]
fn opencode_main_context_style() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "Style marker.\n")]);
    let config = format!("{MK}{ENABLE}output_style = \"mk:acme:a\"\n");
    let out = launch(&fx, Launch { agent: "opencode", ..cc(&config) });
    let none = launch(&fx, Launch { agent: "opencode", ..cc(&format!("{MK}{ENABLE}output_style = \"none\"\n")) });
    let driver = r#"
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const source = readFileSync(process.argv[1], 'utf8').replace('import { Plugin } from "@opencode/plugin";', 'const Plugin = { define: x => x };');
const plugin = (await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'))).default;
const hooks = {};
const ctx = {
  location: { directory: process.cwd() },
  tool: { hook: async () => {} },
  session: { hook: async (name, fn) => { hooks[name] = fn; } },
  event: { subscribe: async function* () {
    yield { type: 'session.created', data: { sessionID: 'main' } };
    yield { type: 'session.created', data: { sessionID: 'child', parentID: 'main' } };
  } },
};
const dispose = await plugin.setup(ctx);
await new Promise(resolve => setImmediate(resolve));
const selected = process.argv[2] === 'yes';
const base = () => [{ type: 'text', text: 'coding instructions' }, { type: 'text', text: 'project instructions' }];
for (const providerID of ['zygo', 'native']) {
  for (const sessionID of ['main', 'child']) {
    const event = { sessionID, model: { providerID, id: 'lead' }, system: base() };
    const check = () => {
      assert.deepEqual(event.system.slice(0, 2), base());
      assert.equal(event.system.filter(x => x.text?.includes('Style marker.')).length, selected && sessionID === 'main' ? 1 : 0);
    };
    await hooks.context(event); check();
    await hooks.context(event); check();
    if (selected && sessionID === 'main') {
      event.system = [...base(), { type: 'text', text: 'retained: Style marker.\n' }];
      await hooks.context(event); check();
    }
    event.system = base(); await hooks.context(event); check();
    event.system = base(); await hooks.compaction(event); check();
    await hooks.context(event); check();
  }
}
dispose();
"#;
    for (session, selected) in [(&out.session, "yes"), (&none.session, "no")] {
        let result = std::process::Command::new("node")
            .args(["--input-type=module", "-e", driver])
            .arg(session.join("opencode/plugins/zygo/index.js"))
            .arg(selected)
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
}

#[test]
fn approved_style_resolution() {
    for case in ["qualified", "default", "none", "ambiguous", "forced", "missing", "approval", "changed"] {
        let fx = fx();
        let (mk, name, prefix) = if case == "default" { ("zygo", "structured-dialog", ACT) } else { ("mk", "acme", MK) };
        let mut styles = vec![("output-styles/a.md", "---\nname: a\n---\nBody.\n")];
        if case == "ambiguous" {
            styles.push(("output-styles/b.md", "B\n"));
        }
        if case == "forced" {
            styles[0].1 = "---\nforce-for-plugin: true\n---\nForbidden\n";
        }
        let e = add(&fx, mk, name, &styles);
        if case != "approval" {
            approve(&fx, &e);
        }
        if case == "changed" {
            std::fs::write(store::entry_dir(&fx.paths.plugin_store, &e).join("output-styles/a.md"), "changed").unwrap();
        }
        let selector = match case {
            "default" => "",
            "none" => "output_style = \"none\"\n",
            "missing" => "output_style = \"mk:acme:z\"\n",
            "qualified" => "output_style = \"mk:acme:a\"\n",
            _ => "output_style = \"mk:acme\"\n",
        };
        let config = format!("{prefix}[plugins]\nenable = [\"{mk}:{name}\"]\n{selector}");
        let a = launch(&fx, cc(&config));
        let b = launch(&fx, Launch { agent: "opencode", ..cc(&config) });
        assert_eq!(a.resolved, b.resolved, "{case}: {:?} {:?}", a.lines, b.lines);
        assert_eq!(a.style_lines(), b.style_lines(), "{case}");
        if case == "qualified" || case == "default" {
            let s = a.resolved.as_ref().expect(case);
            assert_eq!(s.body, "Body.\n", "{case}");
            assert_eq!(s.native_name, format!("{name}:a"), "{case}");
            assert_eq!(s.selector.marketplace, mk);
            assert_eq!(s.selector.plugin, name);
            assert_eq!(s.selector.style.as_deref(), Some("a"));
        } else {
            assert!(a.resolved.is_none(), "{case}");
            let reason = match case {
                "ambiguous" => Some("has 2 styles"),
                "forced" => Some("sets force-for-plugin"),
                "missing" => Some("has no such style"),
                "approval" | "changed" => Some("is not delivered"),
                _ => None,
            };
            if let Some(reason) = reason {
                assert_eq!(a.style_lines().len(), 1, "{case}");
                assert!(a.style_lines()[0].contains(reason), "{case}: {:?}", a.lines);
            } else {
                assert!(a.style_lines().is_empty(), "{case}");
            }
        }
    }
}

#[test]
fn output_style_user_key_writes_the_client_value() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "Be short.\n")]);
    let o = launch(&fx, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme\"\n")));
    assert_eq!(o.style(), Some("acme:a"), "{:?}", o.lines);
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
}

#[test]
fn output_style_profile_key_wins_and_none_selects_default() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "A.\n"), ("output-styles/b.md", "B.\n")]);
    let base = format!("{MK}{ENABLE}output_style = \"mk:acme:a\"\n");
    let o = launch(&fx, Launch { profile: Some("r"), ..cc(&format!("{base}[profile.r]\noutput_style = \"mk:acme:b\"\n")) });
    assert_eq!(o.style(), Some("acme:b"), "{:?}", o.lines);
    let o = launch(&fx, Launch { profile: Some("r"), ..cc(&format!("{base}[profile.r]\noutput_style = \"none\"\n")) });
    assert_eq!(o.style(), Some("default"), "{:?}", o.lines);
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
}

#[test]
fn output_style_no_key_and_no_default_plugin_writes_nothing() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "A.\n")]);
    let o = launch(&fx, cc(&format!("{MK}{ENABLE}")));
    assert_eq!(o.style(), None);
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
}

#[test]
fn output_style_each_not_applied_line_once() {
    let once = |o: &Out, want: &str| {
        assert_eq!(o.lines.iter().filter(|l| *l == want).count(), 1, "{want}: {:?}", o.lines);
        assert_eq!(o.style(), None, "{want}");
    };
    // Not selected.
    let fx1 = fx();
    acme(&fx1, &[("output-styles/a.md", "A.\n")]);
    once(
        &launch(&fx1, cc(&format!("{MK}[plugins]\noutput_style = \"mk:acme\"\n"))),
        "output style mk:acme: not applied, plugin mk:acme is not delivered",
    );
    // Not approved.
    let fx2 = fx();
    add(&fx2, "mk", "acme", &[("output-styles/a.md", "A.\n")]);
    once(
        &launch(&fx2, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme\"\n"))),
        "output style mk:acme: not applied, plugin mk:acme is not delivered",
    );
    // No such style; a forced style; a value that is not a style name.
    let fx3 = fx();
    acme(&fx3, &[("output-styles/a.md", "A.\n"), ("output-styles/f.md", "---\nforce-for-plugin: true\n---\nF.\n")]);
    once(
        &launch(&fx3, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme:z\"\n"))),
        "output style mk:acme:z: not applied, plugin mk:acme has no such style",
    );
    once(
        &launch(&fx3, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme:f\"\n"))),
        "output style mk:acme:f: not applied, the style sets force-for-plugin",
    );
    let bad_cfg = merged(&fx3, &format!("{MK}{ENABLE}output_style = \"bad\"\n"), "");
    let (bad_req, bad_warnings) = zygo_plugins::select::resolve_output_style(&bad_cfg, None, Default::default());
    assert_eq!(bad_req, zygo_plugins::select::StyleRequest::DefaultStyle);
    assert_eq!(bad_warnings, ["zygo: plugins.output_style ignored: must be a style name"]);
    assert_eq!(launch(&fx3, cc(&format!("{MK}{ENABLE}output_style = \"bad\"\n"))).style(), None);
}

#[test]
fn output_style_explicit_value_wins_over_user_settings() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "A.\n")]);
    let o = launch(
        &fx,
        Launch { args: vec!["--settings".into(), "{\"outputStyle\":\"x\"}".into()], ..cc(&format!("{MK}{ENABLE}output_style = \"mk:acme\"\n")) },
    );
    assert_eq!(o.style(), Some("acme:a"));
}

#[test]
fn output_style_opencode_writes_only_the_selected_style_in_the_hook() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "Be short.\n")]);
    let o = launch(&fx, Launch { agent: "opencode", ..cc(&format!("{MK}{ENABLE}output_style = \"mk:acme\"\n")) });
    assert!(o.lines.is_empty(), "{:?}", o.lines);
    assert_eq!(o.resolved.as_ref().map(|s| s.body.as_str()), Some("Be short.\n"));
    assert!(session_text(&o.session).contains("Be short."));
    assert!(!o.env.iter().any(|(_, v)| v.contains("Be short.")));
    let o = launch(&fx, Launch { agent: "opencode", ..cc(&format!("{MK}{ENABLE}output_style = \"none\"\n")) });
    assert!(o.lines.is_empty(), "{:?}", o.lines);
    assert!(!session_text(&o.session).contains("Be short."));
}

#[test]
fn output_style_login_mode_writes_the_key() {
    let fx = fx();
    acme(&fx, &[("output-styles/a.md", "A.\n")]);
    let o = launch(&fx, Launch { login: true, ..cc(&format!("{MK}{ENABLE}output_style = \"mk:acme\"\n")) });
    assert_eq!(o.style(), Some("acme:a"));
}

// The default fixture without git: the built-in `zygo` with the stored `structured-dialog`.

fn sd_plugin(fx: &Fx, styles: &[(&str, &str)]) -> StoredEntry {
    let mut e = add(fx, "zygo", "structured-dialog", styles);
    // It is external, as the real one is: a plugin in the marketplace tree needs no approval (PS§6.11, note 2026-12-27).
    let repo = "act101-ai/structured-dialog".into();
    e.origin = Some(store::Origin { repo, path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
    let mut m = store::read_manifest(&fx.paths.plugin_store).unwrap().unwrap();
    m.plugins.iter_mut().filter(|x| x.plugin == e.plugin).for_each(|x| *x = e.clone());
    store::write_manifest(&fx.paths.plugin_store, &m).unwrap();
    e
}

const SD_STYLE: (&str, &str) = ("output-styles/structured-dialog.md", "Be structured.\n");

fn dflt(user: &str) -> Launch<'static> {
    Launch { builtin_mk: ACT, ..cc(user) }
}

#[test]
fn default_style_after_approval_writes_output_style_and_no_line() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    approve(&fx, &e);
    let o = launch(&fx, dflt(""));
    assert!(o.session.join("plugins/structured-dialog/output-styles/structured-dialog.md").is_file());
    assert_eq!(o.style(), Some("structured-dialog:structured-dialog"));
    assert!(!o.lines.iter().any(|l| l.contains("output style") || l.contains("code needs approval")), "{:?}", o.lines);
}

#[test]
fn default_style_before_approval_prints_only_the_approval_line() {
    let fx = fx();
    sd_plugin(&fx, &[SD_STYLE]);
    let o = launch(&fx, dflt(""));
    assert_eq!(o.lines, vec![SD_APPROVAL.to_string()]);
    assert_eq!(o.style(), None);
    assert!(!o.session.join("plugins/structured-dialog").exists());
    assert!(!fx.paths.approvals_file.exists());
}

#[test]
fn default_style_none_and_profiles() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    approve(&fx, &e);
    let o = launch(&fx, dflt("[plugins]\noutput_style = \"none\"\n"));
    assert!(o.session.join("plugins/structured-dialog/output-styles/structured-dialog.md").is_file());
    assert_eq!(o.style(), Some("default"));
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
    let other = add(&fx, "mk", "other", &[("output-styles/o.md", "O.\n")]);
    approve(&fx, &other);
    let user = format!("{MK}[plugins]\nenable = [\"mk:other\"]\n[profile.r]\noutput_style = \"mk:other\"\n");
    let o = launch(&fx, Launch { profile: Some("r"), ..dflt(&user) });
    assert_eq!(o.style(), Some("other:o"), "{:?}", o.lines);
    let user = format!("{MK}[plugins]\nenable = [\"mk:other\"]\noutput_style = \"mk:other\"\n[profile.r]\noutput_style = \"none\"\n");
    let o = launch(&fx, Launch { profile: Some("r"), ..dflt(&user) });
    assert_eq!(o.style(), Some("default"), "{:?}", o.lines);
}

#[test]
fn default_style_disabled_writes_nothing() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    approve(&fx, &e);
    let o = launch(&fx, dflt("[plugins]\ndisable = [\"zygo:structured-dialog\"]\n"));
    assert!(!o.session.join("plugins/structured-dialog").exists());
    assert_eq!(o.style(), None);
    assert!(!o.lines.iter().any(|l| l.contains("structured-dialog")), "{:?}", o.lines);
}

#[test]
fn default_style_opencode_prints_no_style_line() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    for approved in [false, true] {
        if approved {
            approve(&fx, &e);
        }
        let o = launch(&fx, Launch { agent: "opencode", ..dflt("") });
        assert!(o.style_lines().is_empty(), "{approved}: {:?}", o.lines);
        assert_eq!(session_text(&o.session).contains("Be structured."), approved, "{approved}");
        assert!(!o.env.iter().any(|(_, v)| v.contains("Be structured.")), "{approved}");
    }
}

#[test]
fn default_style_failures_keep_the_launch() {
    // Not stored.
    let fx1 = fx();
    let o = launch(&fx1, dflt(""));
    assert_eq!(o.style(), None);
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
    // Two style files: one launch warning (B5).
    {
        let fx = fx();
        let e = sd_plugin(&fx, &[SD_STYLE, ("output-styles/other.md", "Other.\n")]);
        approve(&fx, &e);
        let o = launch(&fx, dflt(""));
        assert_eq!(o.style(), None, "{:?}", o.lines);
        assert_eq!(
            o.style_lines(),
            ["output style zygo:structured-dialog (default): not applied, plugin zygo:structured-dialog has 2 styles (other, structured-dialog); write zygo:structured-dialog:<style>"],
            "{:?}",
            o.lines
        );
    }
    // One forced style file.
    {
        let styles = vec![("output-styles/structured-dialog.md", "---\nforce-for-plugin: true\n---\nForced.\n")];
        let fx = fx();
        let e = sd_plugin(&fx, &styles);
        approve(&fx, &e);
        let o = launch(&fx, dflt(""));
        assert_eq!(o.style(), None, "{styles:?}");
        assert!(o.style_lines().is_empty(), "{styles:?}: {:?}", o.lines);
    }
}

#[test]
fn default_style_explicit_key_wins() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    approve(&fx, &e);
    let other = add(&fx, "mk", "other", &[("output-styles/o.md", "O.\n")]);
    approve(&fx, &other);
    let o = launch(&fx, dflt(&format!("{MK}[plugins]\nenable = [\"mk:other\"]\noutput_style = \"mk:other\"\n")));
    assert_eq!(o.style(), Some("other:o"), "{:?}", o.lines);
}

#[test]
fn default_style_user_layer_zygo_is_not_on_by_default() {
    let fx = fx();
    let e = sd_plugin(&fx, &[SD_STYLE]);
    approve(&fx, &e);
    let cfg = merged(&fx, ACT, "");
    let id = PluginId { marketplace: "zygo".into(), plugin: "structured-dialog".into() };
    assert!(!selection(&cfg, None).default_on.contains(&id));
    let o = launch(&fx, cc(ACT));
    assert!(!o.session.join("plugins/structured-dialog").exists());
    assert_eq!(o.style(), None);
    assert!(o.style_lines().is_empty(), "{:?}", o.lines);
}

#[test]
fn claude_style_session_copy() {
    for login in [false, true] {
        let fx = fx();
        let original = "---\nname: a\ndescription: sample\nkeep-coding-instructions: false\n---\nStyle marker.\n";
        let e = acme(&fx, &[("output-styles/a.md", original)]);
        let config = format!("{MK}{ENABLE}output_style = \"mk:acme:a\"\n");
        let args = vec!["--settings".into(), "{\"outputStyle\":\"stale\"}".into()];
        let out = launch(&fx, Launch { login, args: args.clone(), ..cc(&config) });
        assert_eq!(out.style(), Some("acme:a"));
        let copy = std::fs::read_to_string(out.session.join("plugins/acme/output-styles/a.md")).unwrap();
        assert!(copy.contains("keep-coding-instructions: true"));
        assert!(!copy.contains("keep-coding-instructions: false"));
        assert!(copy.contains("description: sample"));
        assert!(copy.contains("Style marker."));
        assert_eq!(std::fs::read_to_string(store::entry_dir(&fx.paths.plugin_store, &e).join("output-styles/a.md")).unwrap(), original);
        let none = launch(&fx, Launch { login, args, ..cc(&format!("{MK}{ENABLE}output_style = \"none\"\n")) });
        assert_eq!(none.style(), Some("default"));
    }
}

#[test]
fn claude_style_session_copy_metadata() {
    for (original, expected) in [
        (
            "---\nname: a\n'keep-coding-instructions': false\ndescription: sample\n---\nBody.\n",
            "---\nname: a\nkeep-coding-instructions: true\ndescription: sample\n---\nBody.\n",
        ),
        ("---\nname: a\n\"keep-coding-instructions\": false\n---\nBody.\n", "---\nname: a\nkeep-coding-instructions: true\n---\nBody.\n"),
        ("---\nname: a\nkeep-coding-instructions: false # comment\n---\nBody.\n", "---\nname: a\nkeep-coding-instructions: true\n---\nBody.\n"),
        ("---\nname: a\nkeep-coding-instructions: true\t# note\n---\nBody.\n", "---\nname: a\nkeep-coding-instructions: true\n---\nBody.\n"),
        ("---\r\nname: a\r\n---\r\nBody.\r\n", "---\r\nname: a\r\nkeep-coding-instructions: true\r\n---\r\nBody.\r\n"),
    ] {
        let fx = fx();
        acme(&fx, &[("output-styles/a.md", original)]);
        let out = launch(&fx, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme:a\"\n")));
        assert_eq!(std::fs::read_to_string(out.session.join("plugins/acme/output-styles/a.md")).unwrap(), expected);
    }
    for original in [
        "---\nname: a\nBody without closing header.\n",
        "---\n? keep-coding-instructions\n: false\n---\nBody.\n",
        "---\nkeep-coding-instructions: false\n'keep-coding-instructions': true\n---\nBody.\n",
        "---\n\"keep-coding-\\u0069nstructions\": false\n---\nBody.\n",
        "---\n  keep-coding-instructions: false\n---\nBody.\n",
        "---\nkeep-coding-instructions: false#nospace\n---\nBody.\n",
        "---\nkeep-coding-instructions: false extra # comment\n---\nBody.\n",
    ] {
        let fx = fx();
        let e = acme(&fx, &[("output-styles/a.md", original)]);
        let result = std::panic::catch_unwind(|| launch(&fx, cc(&format!("{MK}{ENABLE}output_style = \"mk:acme:a\"\n"))));
        assert!(result.is_err(), "ambiguous metadata must be rejected");
        assert_eq!(std::fs::read_to_string(store::entry_dir(&fx.paths.plugin_store, &e).join("output-styles/a.md")).unwrap(), original);
    }
}

// ---- HB-11: a failed plugin snapshot still reports a requested output style that is not applied (PS§6.6) ----

/// The delivery lines of Claude Code when the snapshot fails: the session folder is a file, so `plugins/` cannot be made.
fn failed_snapshot_lines(user: &str) -> Vec<String> {
    let fx = fx();
    let cfg = merged(&fx, user, "");
    let sel = selection(&cfg, zygo_config::profile::select(&cfg, None).as_ref());
    let blocked = fx.root.join("session-is-a-file");
    std::fs::write(&blocked, "x").unwrap();
    let sd = SessionDir::new(blocked);
    let req = PluginRequest { paths: &fx.paths, session_dir: &sd, selection: &sel, search: None, deadline: deadline(), work_size: None };
    let claude = ClaudeCode::new("claude", fx.root.join("managed-settings.json"), fx.root.join("bin").join("zygo"));
    claude.deliver_plugins(&req).lines
}

#[test]
fn failed_snapshot_with_an_explicit_style_adds_the_not_applied_line() {
    let lines = failed_snapshot_lines(&format!("{MK}[plugins]\noutput_style = \"mk:acme\"\n"));
    assert_eq!(lines, vec!["plugins: partial".to_string(), "output style mk:acme: not applied, plugin mk:acme is not delivered".to_string()]);
}

#[test]
fn failed_snapshot_with_the_default_request_gives_only_partial() {
    assert_eq!(failed_snapshot_lines(MK), vec!["plugins: partial".to_string()]);
}
