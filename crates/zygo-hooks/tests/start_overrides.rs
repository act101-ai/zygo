//! FM-29: the session-start hook applies the session overrides of each module toggle key with `session: true` in a
//! loop over the registry (feature-modules design FM§6.1, the row `session_start.rs` `with_overrides`; FM§6.3;
//! acceptance items 33 and 34). The session text and the mechanics text are the texts of today for each case. No test
//! spawns an agent or reads a clock.

use zygo_core::{
    hook::{HookInput, HookOutput},
    module::{Module, Toggle, ToggleKey},
    overrides::Overrides,
    session_dir::SessionDir,
    session_view::SessionView,
    Agent,
};
use zygo_hooks::{
    session_start,
    session_text::{build, mechanics},
};

/// The module toggle keys that a session override can set, in the order of `Module::ALL`.
fn session_keys() -> Vec<ToggleKey> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) if k.session => Some(k),
            _ => None,
        })
        .collect()
}

/// The module toggle keys that a session override cannot set, in the order of `Module::ALL`.
fn other_keys() -> Vec<&'static str> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) if !k.session => Some(k.key),
            _ => None,
        })
        .collect()
}

/// An OpenCode view (the session text is plain text) with each toggle on.
fn view() -> SessionView {
    SessionView {
        session: "S1".into(),
        agent: "opencode".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        role_prompt: Some("ROLE".into()),
        results: true,
        navigation: true,
        work_units: true,
        compact_tool: true,
        mail: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
}

fn sd() -> (tempfile::TempDir, SessionDir) {
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().join("s"));
    d.create().unwrap();
    (t, d)
}

fn plain(o: anyhow::Result<HookOutput>) -> String {
    match o.unwrap() {
        HookOutput::Text(t) => t,
        other => panic!("not plain text: {}", other.to_stdout()),
    }
}

/// The session text, the subagent mechanics text and `mechanics_with_overrides` of the hook for the folder `d`.
fn texts(d: &SessionDir) -> (String, String, String) {
    let input = || HookInput::parse("opencode".parse::<Agent>().unwrap(), b"{}").unwrap();
    let main = input();
    let mut sub = input();
    sub.cli_event = Some("subagent".into());
    let v = SessionView::load(d).unwrap();
    (plain(session_start::run_in(&main, d)), plain(session_start::run_in(&sub, d)), session_start::mechanics_with_overrides(d, &v))
}

/// The rule of today for one field: the override when it is set, else the view value.
fn today(ov: Option<bool>, view: bool) -> bool {
    ov.unwrap_or(view)
}

/// The two keys of today; a new `session: true` key makes this test name it.
#[test]
fn startoverrides_the_session_keys_are_results_and_work_units() {
    let keys: Vec<&str> = session_keys().iter().map(|k| k.key).collect();
    assert_eq!(keys, ["results", "work_units"]);
}

/// Acceptance item 34: for each case of (override: none, true, false) and (view value: true, false) of `results` and
/// of `work_units` (36 cases), the session text and the mechanics text equal the texts of today.
#[test]
fn startoverrides_each_case_gives_the_texts_of_today() {
    let ovs = [None, Some(true), Some(false)];
    let mut cases = 0;
    for r_ov in ovs {
        for r_view in [true, false] {
            for u_ov in ovs {
                for u_view in [true, false] {
                    let (_t, d) = sd();
                    let v = SessionView { results: r_view, work_units: u_view, ..view() };
                    v.save(&d).unwrap();
                    Overrides { results: r_ov, work_units: u_ov, ..Default::default() }.save(&d).unwrap();
                    let want = SessionView { results: today(r_ov, r_view), work_units: today(u_ov, u_view), ..v.clone() };
                    let (session, sub, mech) = texts(&d);
                    let case = format!("results {r_ov:?}/{r_view}, work_units {u_ov:?}/{u_view}");
                    assert_eq!(session, build(&want), "session text, {case}");
                    assert_eq!(sub, mechanics(&want), "subagent text, {case}");
                    assert_eq!(mech, mechanics(&want), "mechanics_with_overrides, {case}");
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 36);
}

/// The texts depend on each session key, so the 36 cases can see a wrong value.
#[test]
fn startoverrides_the_texts_see_each_session_key() {
    for k in session_keys() {
        let mut on = view();
        let mut off = view();
        assert!(on.set_toggle(k.key, true) && off.set_toggle(k.key, false), "{}: the view holds no copy", k.key);
        assert_ne!(mechanics(&on), mechanics(&off), "{}", k.key);
        assert_ne!(build(&on), build(&off), "{}", k.key);
    }
}

/// A key with `session: false` is not changed by an override file that holds it: the texts equal the texts with no
/// override file, for each view value.
#[test]
fn startoverrides_a_key_without_session_is_not_changed() {
    let others = other_keys();
    assert!(!others.is_empty());
    for view_on in [true, false] {
        for file_on in [true, false] {
            let mut v = view();
            for k in &others {
                v.set_toggle(k, view_on);
            }
            let (_t, plain_d) = sd();
            v.save(&plain_d).unwrap();
            let (_t2, d) = sd();
            v.save(&d).unwrap();
            let body: serde_json::Map<String, serde_json::Value> = others.iter().map(|k| (k.to_string(), file_on.into())).collect();
            std::fs::write(d.overrides_json(), serde_json::to_vec(&body).unwrap()).unwrap();
            assert_eq!(texts(&d), texts(&plain_d), "view {view_on}, file {file_on}");
            assert_eq!(SessionView::load(&d).unwrap(), v, "the hook does not write the view");
        }
    }
}

/// The body of `fn with_overrides` in `session_start.rs`.
fn with_overrides_body() -> &'static str {
    let src = include_str!("../src/session_start.rs");
    let start = src.find("fn with_overrides(").expect("fn with_overrides is in session_start.rs");
    let rest = &src[start..];
    let end = rest.find("\n}\n").expect("the end of fn with_overrides");
    &rest[..end]
}

/// `.name` as a field access in `text`: `.name` with no identifier character after it.
fn reads_field(text: &str, name: &str) -> bool {
    let pat = format!(".{name}");
    text.match_indices(&pat).any(|(i, _)| !text[i + pat.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Acceptance item 33: `with_overrides` has no read and no write of `results` or `work_units` by a field name.
#[test]
fn startoverrides_with_overrides_names_no_toggle_field() {
    let body = with_overrides_body();
    for name in ["results", "work_units"] {
        assert!(!reads_field(body, name), "with_overrides names the field `{name}`:\n{body}");
    }
}
