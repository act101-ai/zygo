//! PH-12: the HUD segment seam and the session-text sentence seam of the plugin host (plugin host design PH§6.3 rows
//! "HUD segment" and "Session-text sentence", the order rule; PH§6.5 fourth item; PH§6.16 last item).
//!
//! Each test lays out its own store copies, `plugins.json` and usage store under a temporary home: no test reads the
//! user's folders or changes the process environment.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use tempfile::TempDir;
use zygo_core::module::Line;
use zygo_core::paths::Paths;
use zygo_core::plugin_set::{ActivePlugin, ActiveSet};
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::Settings;
use zygo_core::Agent;
use zygo_hooks::session_text::{self, build, mechanics, mechanics_with, plugin_sentences, PluginSentence};
use zygo_hooks::statusline::plugin_segments;
use zygo_hooks::statusline::plugins::{self, StatusPayload};
use zygo_hooks::statusline::render::{render, ColorMode, HudData, IconSet, RenderEnv};
use zygo_plugin_host::testing::component;
use zygo_plugin_host::SessionFacts;

/// The common part of the test components: memory and `cabi_realloc`. Return areas at 1024, static text at 2048.
const HEAD: &str = r#"
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 16384))
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
    (local $p i32)
    global.get $heap
    local.get 2
    i32.add
    i32.const 1
    i32.sub
    i32.const 0
    local.get 2
    i32.sub
    i32.and
    local.set $p
    local.get $p
    local.get 3
    i32.add
    global.set $heap
    local.get $p)
  ;; Text with an escape, a color code and a new line.
  (data (i32.const 2048) "a\1b[31mb\0ac")
"#;

/// The prelude of a function body: the first letter of the contribution name picks the behavior. `S` spins past the
/// deadline, `T` traps, `N` gives nothing.
const PICK: &str = r#"
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 83)) (then (loop $spin (br $spin))))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 84)) (then unreachable))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 78))
      (then (i32.store8 (i32.const 1024) (i32.const 0)) (return (i32.const 1024))))
"#;

/// A plugin whose segments give their own name as text with the drop priority `drop`; a name that starts with `x`
/// gives the text at 2048.
fn segment_wat(drop: u32) -> String {
    format!(
        r#"(module {HEAD}
  (func (export "zygo:host/segment@1.0.0#render") (param i32 i32 i32 i32 i32) (result i32)
    {PICK}
    (i32.store8 (i32.const 1024) (i32.const 1))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 120))
      (then (i32.store (i32.const 1028) (i32.const 2048)) (i32.store (i32.const 1032) (i32.const 9)))
      (else (i32.store (i32.const 1028) (local.get 0)) (i32.store (i32.const 1032) (local.get 1))))
    (i32.store (i32.const 1036) (i32.const {drop}))
    (i32.const 1024)))"#
    )
}

/// A plugin whose sentences give their own name as text; a name that starts with `x` gives the text at 2048.
fn sentence_wat() -> String {
    format!(
        r#"(module {HEAD}
  (func (export "zygo:host/sentence@1.0.0#sentence") (param i32 i32 i32 i32) (result i32)
    {PICK}
    (i32.store8 (i32.const 1024) (i32.const 1))
    (if (i32.eq (i32.load8_u (local.get 0)) (i32.const 120))
      (then (i32.store (i32.const 1028) (i32.const 2048)) (i32.store (i32.const 1032) (i32.const 9)))
      (else (i32.store (i32.const 1028) (local.get 0)) (i32.store (i32.const 1032) (local.get 1))))
    (i32.const 1024)))"#
    )
}

struct Rig {
    _t: TempDir,
    home: PathBuf,
    paths: Paths,
    dir: SessionDir,
}

fn rig() -> Rig {
    let t = tempfile::tempdir().unwrap();
    let home = t.path().to_path_buf();
    let paths = Paths {
        config_file: home.join("config.toml"),
        cache_dir: home.join("cache"),
        data_dir: home.join("data"),
        sessions_dir: home.join("cache/sessions"),
        marketplaces_dir: home.join("cache/marketplaces"),
        plugin_store: home.join("data/plugins"),
        approvals_file: home.join("data/approvals.toml"),
        usage_db: home.join("data/usage.db"),
    };
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    // The usage store, as the launch makes it: the faults of the session go there (PH§6.5).
    zygo_usage::Store::open(&paths.usage_db).unwrap();
    let dir = SessionDir::new(paths.sessions_dir.join("S1"));
    dir.create().unwrap();
    Rig { _t: t, home, paths, dir }
}

/// The store copy of plugin `name` of the marketplace `mk`: `zygo/plugin.toml` with `contributes`, and the component
/// of `wat`. The digest is a hash of the component bytes, so two components never share a precompiled file.
fn plugin(r: &Rig, name: &str, contributes: &str, wat: &str) -> ActivePlugin {
    let store = r.home.join("store").join(name);
    let zygo = store.join("zygo");
    std::fs::create_dir_all(&zygo).unwrap();
    std::fs::write(
        zygo.join("plugin.toml"),
        format!("name = \"{name}\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n\n[contributes]\n{contributes}\n"),
    )
    .unwrap();
    let wasm = component(wat);
    let mut h = DefaultHasher::new();
    wasm.hash(&mut h);
    std::fs::write(zygo.join("plugin.wasm"), &wasm).unwrap();
    ActivePlugin {
        name: name.into(),
        marketplace: "mk".into(),
        version: "1.0.0".into(),
        digest: format!("{:016x}", h.finish()),
        interface: 1,
        toggle: None,
        store_dir: store,
        config: String::new(),
    }
}

fn save(r: &Rig, plugins: Vec<ActivePlugin>) {
    ActiveSet { set_id: "set".into(), plugins, toggles: Vec::new() }.save(&r.dir).unwrap();
}

fn text_env(width: u16) -> RenderEnv {
    RenderEnv { icons: IconSet::Plain, color: ColorMode::Off, width, force_panic: false }
}

/// The data of one render: a branch and the outcome `offline` (no status data).
fn data() -> HudData {
    HudData { branch: Some("main".into()), ..Default::default() }
}

fn hud(d: &HudData, width: u16) -> String {
    render(d, &text_env(width), &Settings::default())
}

/// The HUD data of a render in the session of `r` at `width`, with the plugin seam applied.
fn applied(r: &Rig, width: u16) -> HudData {
    let mut d = data();
    plugins::apply(&mut d, &r.dir.root, &r.paths, width);
    d
}

fn view() -> SessionView {
    SessionView {
        session: "S1".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        results: true,
        navigation: false,
        work_units: true,
        ..Default::default()
    }
}

fn facts() -> SessionFacts {
    SessionFacts { id: "S1".into(), client: "{\"agent\":\"claude-code\"}".into(), toggles: Vec::new(), guard_level: String::new() }
}

fn cells(s: &str) -> u16 {
    zygo_hooks::statusline::width::cells(s) as u16
}

#[test] // PH§6.3 row "HUD segment", the order rule; H§6.7: the place in the layout and the drop by priority
fn a_plugin_segment_renders_at_its_place_and_is_dropped_for_width_by_its_priority() {
    let r = rig();
    let p1 = plugin(&r, "p1", "segments = [\"alpha\", \"beta\"]", &segment_wat(5));
    let p2 = plugin(&r, "p2", "segments = [\"gamma\"]", &segment_wat(9));
    save(&r, vec![p2, p1]);

    let core = hud(&data(), 200);
    let d = applied(&r, 200);
    let got: Vec<(&str, &str, u32, Line)> = d.plugins.iter().map(|p| (p.name.as_str(), p.text.as_str(), p.drop, p.line)).collect();
    assert_eq!(got, vec![("alpha", "alpha", 5, Line::One), ("beta", "beta", 5, Line::One), ("gamma", "gamma", 9, Line::One)]);
    // After the groups of the layout, one group each, in the order of the contributions: plugins by name.
    assert_eq!(hud(&d, 200), format!("{core}  alpha  beta  gamma"));

    // The highest drop priority goes first, then the others, before any segment of the core.
    let w = cells(&core) + cells("  alpha  beta");
    assert_eq!(hud(&d, w), format!("{core}  alpha  beta"));
    assert_eq!(hud(&d, cells(&core)), core);
}

#[test] // PH§6.5, PH-C2: nothing, a trap and a deadline miss are absent contributions; the rest of the line stays
fn a_segment_that_gives_nothing_traps_or_misses_its_deadline_renders_nothing() {
    let r = rig();
    let q = plugin(&r, "q", "segments = [\"None\", \"Trap\", \"Spin\", \"ok\"]", &segment_wat(1));
    save(&r, vec![q]);

    let d = applied(&r, 200);
    let names: Vec<&str> = d.plugins.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["ok"]);
    assert_eq!(hud(&d, 200), format!("{}  ok", hud(&data(), 200)));
    assert!(d.plugin_lines.is_empty(), "{:?}", d.plugin_lines);
}

#[test] // PH§6.5 fourth item: `plugin <name> off: faults` on the next HUD refresh
fn a_plugin_turned_off_by_faults_gives_the_off_line_on_the_next_render() {
    let r = rig();
    let f = plugin(&r, "f", "segments = [\"Trap\"]", &segment_wat(1));
    save(&r, vec![f]);

    // Three renders, three faults: the third turns the plugin off; no line yet.
    for _ in 0..3 {
        let d = applied(&r, 200);
        assert!(d.plugins.is_empty());
        assert!(d.plugin_lines.is_empty(), "{:?}", d.plugin_lines);
    }
    // The next render: the off line, after the HUD lines.
    let d = applied(&r, 200);
    assert_eq!(d.plugin_lines, vec!["plugin mk:f off: faults".to_string()]);
    let out = hud(&d, 200);
    assert_eq!(out, format!("{}\nplugin mk:f off: faults", hud(&data(), 200)));
    // Once: the render after it has no off line and no segment of the plugin.
    let d = applied(&r, 200);
    assert!(d.plugin_lines.is_empty(), "{:?}", d.plugin_lines);
    assert_eq!(hud(&d, 200), hud(&data(), 200));
}

#[test] // PH§6.3 row "Session-text sentence", the order rule
fn a_plugin_sentence_is_at_its_place_in_the_order_list_else_after_the_core_sentences() {
    let r = rig();
    let s = plugin(&r, "s", "sentences = [\"zeta\", \"nav\", \"None\", \"Trap\"]", &sentence_wat());
    save(&r, vec![s]);

    let v = view();
    let mut session = zygo_hooks::plugin_session(&r.dir, &r.paths).expect("the session has plugins");
    // `plugin_sentences` gives the texts in the order of the contributions: the listed name first.
    assert_eq!(plugin_sentences(&mut session, &facts()), vec!["nav".to_string(), "zeta".to_string()]);

    let named = session_text::session_plugin_sentences(&r.dir, &r.paths, &v);
    assert_eq!(named, vec![PluginSentence { name: "nav".into(), text: "nav".into() }, PluginSentence { name: "zeta".into(), text: "zeta".into() }]);
    // `nav` of the core is off in this view: the plugin's `nav` takes its place before `trailer`; `zeta` is last.
    let core = mechanics(&v);
    let (head, trailer) = core.split_at(core.find("Add the commit trailers").unwrap());
    assert_eq!(mechanics_with(&v, &named), format!("{head}nav {trailer} zeta"));
    assert!(session_text::build_with(&v, &named).ends_with(&format!("{head}nav {trailer} zeta")));
}

#[test] // PH§6.16 last item, H-C6: a plugin's text passes the same scrub as module text
fn segment_and_sentence_text_pass_the_scrub() {
    let r = rig();
    let seg = plugin(&r, "g", "segments = [\"xseg\"]", &segment_wat(1));
    let sen = plugin(&r, "h", "sentences = [\"xsen\"]", &sentence_wat());
    save(&r, vec![seg, sen]);

    let d = applied(&r, 200);
    assert_eq!(d.plugins.len(), 1);
    assert_eq!(d.plugins[0].text, "a\\u{1b}[31mb\\nc");
    let out = render(&d, &RenderEnv { icons: IconSet::Plain, color: ColorMode::Ansi256, width: 200, force_panic: false }, &Settings::default());
    assert!(out.contains("a\\u{1b}[31mb\\nc"), "{out:?}");
    assert!(!out.contains("\x1b[31mb"), "{out:?}");
    assert!(!out.contains('\n'), "{out:?}");

    let named = session_text::session_plugin_sentences(&r.dir, &r.paths, &view());
    assert_eq!(named, vec![PluginSentence { name: "xsen".into(), text: "a\\u{1b}[31mb\\nc".into() }]);
    let m = mechanics_with(&view(), &named);
    assert!(!m.contains('\x1b') && !m.contains('\n'), "{m:?}");
}

#[test] // PH-C1: with no `plugins.json` the HUD and the session text are the bytes of today
fn with_no_plugins_json_the_line_and_the_text_are_the_bytes_of_today() {
    let r = rig();
    assert!(zygo_hooks::plugin_session(&r.dir, &r.paths).is_none());
    let d = applied(&r, 200);
    assert_eq!(d, data());
    for w in [200, 40, 20] {
        assert_eq!(hud(&d, w), hud(&data(), w));
    }
    let payload = StatusPayload::of(&data());
    assert!(serde_json::to_value(&payload).unwrap().is_object());

    let v = view();
    assert!(session_text::session_plugin_sentences(&r.dir, &r.paths, &v).is_empty());
    assert_eq!(mechanics_with(&v, &[]), mechanics(&v));
    assert_eq!(session_text::build_with(&v, &[]), build(&v));
    assert_eq!(zygo_hooks::session_start::mechanics_with_overrides(&r.dir, &v), mechanics(&v));

    // An empty set is the same as no file.
    save(&r, Vec::new());
    assert!(zygo_hooks::plugin_session(&r.dir, &r.paths).is_none());
    assert_eq!(applied(&r, 200), data());
}

#[test] // the produced seam: `plugin_segments` with a payload and a width
fn plugin_segments_gives_text_drop_and_line() {
    let r = rig();
    let p = plugin(&r, "p", "segments = [\"one\"]", &segment_wat(3));
    save(&r, vec![p]);
    let mut s = zygo_hooks::plugin_session(&r.dir, &r.paths).unwrap();
    let got = plugin_segments(&mut s, &StatusPayload::of(&data()), 80);
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].name.as_str(), got[0].text.as_str(), got[0].drop, got[0].line), ("one", "one", 3, Line::One));
}
