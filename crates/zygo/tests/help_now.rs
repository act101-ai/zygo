//! The `now:` text of `zygo help` comes from the verb row (feature-modules design FM§6.7, FM-D9; acceptance items 16
//! and 33): `Verb.now`, and the module toggles through `Toggles` (D41: the config source on the merged config, which
//! holds the session overrides that `Merged::with_overrides` accepted).

use std::path::{Path, PathBuf};

use zygo::cmd::help::run;
use zygo::cmd::verbs::{VerbCtx, VERBS};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::verbs::VERB_SPECS;

/// The verbs that have a `now:` text before FM-12 (`help.rs` `value`).
const WITH_NOW: [&str; 8] = ["compact", "results", "redaction", "guards", "units", "profile", "compact-tool", "statusline"];

const HELP_RS: &str = "src/cmd/help.rs";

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

fn ctx(root: &Path, session: Option<&Path>) -> VerbCtx {
    VerbCtx { slash: false, save: false, session_dir: session.map(|p| SessionDir::new(p.to_path_buf())), paths: paths(root) }
}

/// A session folder under `root` with `team.toml` and `overrides.json` as given.
fn session(root: &Path, team: Option<&str>, overrides: &str) -> PathBuf {
    let sd = SessionDir::new(root.join("s"));
    sd.create().unwrap();
    if let Some(t) = team {
        std::fs::write(sd.root.join("team.toml"), t).unwrap();
    }
    std::fs::write(sd.overrides_json(), overrides).unwrap();
    sd.root
}

fn line<'a>(out: &'a str, name: &str) -> &'a str {
    out.lines().find(|l| l.split(' ').next() == Some(name)).unwrap_or_else(|| panic!("{name}: {out}"))
}

/// The text of `help.rs` before its `#[cfg(test)]` module.
fn help_source() -> String {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(HELP_RS)).unwrap();
    match src.find("#[cfg(test)]") {
        Some(i) => src[..i].to_string(),
        None => src,
    }
}

#[test] // FM§6.7: the row `i` of `VERBS` points to the row `i` of `VERB_SPECS`
fn helpnow_verbs_follow_verb_specs() {
    assert_eq!(VERBS.len(), VERB_SPECS.len());
    for (i, v) in VERBS.iter().enumerate() {
        assert!(std::ptr::eq(v.spec, &VERB_SPECS[i]), "row {i}: {}", v.spec.name);
    }
}

#[test] // FM§6.7: each verb with a `now:` text today has a `now` function; each other verb has `None`
fn helpnow_each_verb_with_a_now_text_has_a_now_function() {
    for n in WITH_NOW {
        assert!(VERBS.iter().any(|v| v.spec.name == n), "{n} is not a verb");
    }
    for v in VERBS {
        assert_eq!(v.now.is_some(), WITH_NOW.contains(&v.spec.name), "{}", v.spec.name);
    }
}

#[test] // item 16: no `match` on a verb name and no comparison with one in `help.rs`, outside its tests
fn helpnow_help_rs_has_no_verb_name_branch() {
    let src = help_source();
    for s in VERB_SPECS {
        let q = format!("\"{}\"", s.name);
        for bad in [format!("{q} =>"), format!("== {q}"), format!("{q} =="), format!("!= {q}"), format!("{q} !=")] {
            assert!(!src.contains(&bad), "{HELP_RS} holds `{bad}`");
        }
    }
    assert!(!src.contains("match name"), "{HELP_RS} holds a `match` on a verb name");
}

#[test] // item 33: no read of a module toggle by its field name; the read is through `Toggles`
fn helpnow_help_rs_reads_toggles_through_toggles() {
    let src = help_source();
    for f in ["features.results", "features.work_units", "features.compact_tool"] {
        assert!(!src.contains(f), "{HELP_RS} reads `{f}` by its field name");
    }
    assert!(src.contains("Toggles::new("), "{HELP_RS} does not read `Toggles`");
    assert!(src.contains(".toggle("), "{HELP_RS} does not give `Toggles` the config source by key");
    assert!(!src.contains("owner("), "{HELP_RS} finds a module by a verb name; each `now` function names its module");
}

#[test] // item 33, behaviour: each of the three module toggles of the config gives the `now:` text of its verb
fn helpnow_config_toggles_give_off_and_on() {
    for (value, text) in [("false", "off"), ("true", "on")] {
        let d = tempfile::tempdir().unwrap();
        let toml = format!("[features]\nresults = {value}\nwork_units = {value}\ncompact_tool = {value}\n");
        std::fs::write(d.path().join("config.toml"), toml).unwrap();
        let out = run(&ctx(d.path(), None), &[], None, false).unwrap();
        assert!(line(&out, "results").contains(&format!("(now: {text}, threshold ")), "{value}: {out}");
        assert!(line(&out, "units").ends_with(&format!("(now: {text})")), "{value}: {out}");
        assert!(line(&out, "compact-tool").ends_with(&format!("(now: {text})")), "{value}: {out}");
    }
}

#[test] // the contract: `help.rs` loads the config one time
fn helpnow_help_rs_loads_the_config_one_time() {
    assert_eq!(help_source().matches("merged(").count(), 1, "{HELP_RS}");
}

#[test] // the text of today, from the config and from a session override
fn helpnow_now_texts_from_config_and_override() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("config.toml"),
        "[features]\nresults = false\ncompact_tool = false\n[results]\ntrim_threshold_bytes = 1234\n[user]\ndefault_profile = \"p\"\n",
    )
    .unwrap();
    let out = run(&ctx(d.path(), None), &[], None, false).unwrap();
    assert!(line(&out, "results").ends_with("(now: off, threshold 1234)"), "{out}");
    assert!(line(&out, "units").ends_with("(now: on)"), "{out}");
    assert!(line(&out, "compact-tool").ends_with("(now: off)"), "{out}");
    assert!(line(&out, "profile").ends_with("(now: p)"), "{out}");
    assert!(!line(&out, "status").contains("(now:"), "{out}");
    let s = session(d.path(), None, r#"{"results":true,"work_units":false}"#);
    let out = run(&ctx(d.path(), Some(&s)), &[], None, false).unwrap();
    assert!(line(&out, "results").ends_with("(now: on, threshold 1234)"), "{out}");
    assert!(line(&out, "units").ends_with("(now: off)"), "{out}");
    let one = run(&ctx(d.path(), Some(&s)), &["units".to_string()], None, false).unwrap();
    assert!(one.ends_with("\nnow: off"), "{one}");
}

#[test] // D41: a team key refuses the session override, so `now:` shows the team value
fn helpnow_team_key_keeps_the_team_value() {
    let d = tempfile::tempdir().unwrap();
    let s = session(d.path(), Some("[features]\nresults = false\nwork_units = false\n"), r#"{"results":true,"work_units":true}"#);
    let out = run(&ctx(d.path(), Some(&s)), &[], None, false).unwrap();
    assert!(line(&out, "results").contains("(now: off, threshold "), "{out}");
    assert!(line(&out, "units").ends_with("(now: off)"), "{out}");
    let s2 = d.path().join("s");
    std::fs::write(s2.join("team.toml"), "[features]\nresults = true\nwork_units = true\n").unwrap();
    std::fs::write(SessionDir::new(s2.clone()).overrides_json(), r#"{"results":false,"work_units":false}"#).unwrap();
    let out = run(&ctx(d.path(), Some(&s2)), &[], None, false).unwrap();
    assert!(line(&out, "results").contains("(now: on, threshold "), "{out}");
    assert!(line(&out, "units").ends_with("(now: on)"), "{out}");
}
