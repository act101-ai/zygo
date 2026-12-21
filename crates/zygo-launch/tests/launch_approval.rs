//! PS§6.11: the approval callback of an interactive launch (PS§13 items 41 to 44, 46; launcher part). Launches with the
//! stub agent. Each marketplace source is a local path that does not exist (`/x/<name>`): the sync fails at once and
//! the staged store stays. Each test holds `SERIAL`, so the stop record of the stop test reaches no other launch. No
//! network, no process-environment change, no timing assertion.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use harness::*;
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_launch::ApprovalCallback;
use zygo_plugins::approve::{approve_in, approve_source_in};
use zygo_plugins::select::{selection, PluginId, Selection};
use zygo_plugins::snapshot::{needs_approval, source_approvable};
use zygo_plugins::store::{self, Origin, PinEntry};

static SERIAL: Mutex<()> = Mutex::new(());

const ACT: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const DEMO_LINE: &str = "plugin mk:demo: code needs approval; run zygo plugins approve mk:demo";

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn far() -> Instant {
    Instant::now() + std::time::Duration::from_secs(3600)
}

/// Stages `<mk>:<name>` with `files` and `.claude-plugin/plugin.json`, records it in the store manifest with the
/// source `/x/<source_mk>` and `origin` = `repo`; gives its digest (`None` for a plugin with no code).
fn stage_as(p: &Paths, mk: &str, name: &str, files: &[(&str, &str)], repo: Option<&str>, source_mk: &str) -> Option<String> {
    let t = tempfile::tempdir().unwrap();
    let mut all: Vec<(String, String)> = files.iter().map(|(r, c)| (r.to_string(), c.to_string())).collect();
    all.push((".claude-plugin/plugin.json".into(), format!(r#"{{"name":"{name}","version":"1.0.0"}}"#)));
    for (rel, text) in &all {
        let f = rel.split('/').fold(t.path().to_path_buf(), |f, s| f.join(s));
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    let copied: Vec<String> = all.iter().map(|(r, _)| r.clone()).collect();
    let staged = store::stage(&p.plugin_store, mk, t.path(), &copied, &Default::default(), far()).unwrap();
    store::swap_in(&p.plugin_store, &staged).unwrap();
    let mut e = staged.entry;
    e.origin = repo.map(|r| Origin { repo: r.into(), path: None, git_ref: None, sha: None, commit: "a".repeat(40) });
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{source_mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e.clone());
    store::write_manifest(&p.plugin_store, &m).unwrap();
    e.digest
}

/// A plugin with code (`scripts/run.sh`) and a skill.
fn code(p: &Paths, mk: &str, name: &str, body: &str) -> String {
    stage_as(p, mk, name, &[("scripts/run.sh", body), ("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n")], None, mk).unwrap()
}

/// The default fixture: `zygo:structured-dialog` with one style (a code item) and `origin`.
fn default_style(p: &Paths) -> String {
    stage_as(p, "zygo", "structured-dialog", &[("output-styles/a.md", "A.\n")], Some("act101-ai/structured-dialog"), "zygo").unwrap()
}

fn user(rig: &Rig, text: &str) {
    std::fs::write(&rig.paths.config_file, text).unwrap();
}

fn mk_on(on: &[&str]) -> String {
    let list: Vec<String> = on.iter().map(|n| format!("\"{n}\"")).collect();
    format!("[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\ndefault_on = [{}]\n", list.join(", "))
}

/// The built-in layer of the harness with the marketplace `zygo` of the default fixture.
fn with_zygo() -> toml::Table {
    let mut b = builtin();
    let t: toml::Table = ACT.parse().unwrap();
    b.insert("marketplace".into(), t["marketplace"].clone());
    b
}

type Calls = Arc<Mutex<Vec<Vec<PluginId>>>>;

/// A test callback: records the ids of each call; asserts that no store lock is held; approves the first `yes_for`
/// ids as `zygo plugins approve` at a terminal would; returns `lines`.
fn recording(paths: &Paths, yes_for: usize, lines: Vec<String>) -> (ApprovalCallback, Calls) {
    let calls: Calls = Arc::default();
    (recording_into(paths, yes_for, lines, &calls), calls)
}

fn recording_into(paths: &Paths, yes_for: usize, lines: Vec<String>, calls: &Calls) -> ApprovalCallback {
    let (c, p) = (calls.clone(), paths.clone());
    let cb: ApprovalCallback = Box::new(move |ids: &[PluginId], sel: &Selection| {
        c.lock().unwrap().push(ids.to_vec());
        let free = store::lock_until(&p.plugin_store, true, Instant::now()).unwrap();
        assert!(free.is_some(), "a store lock is held during the callback");
        drop(free);
        let state = store::state(&p.plugin_store);
        for i in ids.iter().take(yes_for) {
            let e = &state.plugins.iter().find(|s| s.entry.marketplace == i.marketplace && s.entry.plugin == i.plugin).unwrap().entry;
            let d = e.digest.as_deref().unwrap();
            match source_approvable(sel, e) {
                Some(url) => approve_source_in(&p.approvals_file, &i.marketplace, &i.plugin, d, &url).unwrap(),
                None => approve_in(&p.approvals_file, &i.marketplace, &i.plugin, d).unwrap(),
            }
        }
        lines.clone()
    });
    cb
}

fn count(text: &str, line: &str) -> usize {
    text.lines().filter(|l| *l == line).count()
}

fn delivered(r: &Run, name: &str) -> bool {
    r.cap.plugins.keys().any(|k| k.starts_with(&format!("{name}/")))
}

#[test] // item 41: "yes" delivers the plugin in this launch, with no approval line
fn launch_approval_yes_delivers_in_this_launch() {
    let _g = serial();
    // (a) The default fixture: a source row, the style of the session.
    let rig = harness::rig();
    default_style(&rig.paths);
    user(&rig, "");
    let (cb, calls) = recording(&rig.paths, 1, vec![]);
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.builtin = Some(with_zygo());
        o.approve = Some(cb);
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(*calls.lock().unwrap(), [vec![id("zygo:structured-dialog")]]);
    assert!(delivered(&r, "structured-dialog"), "{:?}", r.cap.plugins.keys());
    assert_eq!(r.cap.settings["outputStyle"], "structured-dialog:a");
    assert!(!r.stderr.contains("code needs approval"), "{}", r.stderr);
    let t: toml::Table = std::fs::read_to_string(&rig.paths.approvals_file).unwrap().parse().unwrap();
    assert_eq!(t["approval"][0]["source"].as_str(), Some("https://github.com/act101-ai/structured-dialog.git"));
    // (b) A second plugin with code: a version row.
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let (cb, _) = recording(&rig.paths, 1, vec![]);
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(cb));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(delivered(&r, "demo"), "{:?}", r.cap.plugins.keys());
    assert_eq!(count(&r.stderr, DEMO_LINE), 0, "{}", r.stderr);
    let t: toml::Table = std::fs::read_to_string(&rig.paths.approvals_file).unwrap().parse().unwrap();
    assert!(t["approval"][0].get("source").is_none(), "{t}");
}

#[test]
fn repository_selection_approval_gates_recording_child() {
    let _g = serial();
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&[]));
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").current_dir(&rig.cwd).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(rig.cwd.join(".zygo.toml"), "[plugins]\nenable = ['mk:demo']\n").unwrap();
    git(&["add", ".zygo.toml"]);
    git(&["-c", "user.name=test", "-c", "user.email=test@example.invalid", "commit", "-qm", "fixture"]);
    let (no, calls) = recording(&rig.paths, 0, vec![]);
    let before = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(no));
    assert_eq!(before.code, 0, "{}", before.stderr);
    assert!(!delivered(&before, "demo"));
    assert_eq!(*calls.lock().unwrap(), [vec![id("mk:demo")]]);
    let (yes, calls) = recording(&rig.paths, 1, vec![]);
    let after = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(yes));
    assert_eq!(after.code, 0, "{}", after.stderr);
    assert_eq!(*calls.lock().unwrap(), [vec![id("mk:demo")]]);
    assert!(delivered(&after, "demo"));
}

#[test] // item 42: "no" writes nothing, the line once, and the next launch asks again
fn launch_approval_no_writes_nothing_and_asks_again() {
    let _g = serial();
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let manifest = std::fs::read(rig.paths.plugin_store.join("manifest.json")).unwrap();
    let calls: Calls = Arc::default();
    for _ in 0..2 {
        let cb = recording_into(&rig.paths, 0, vec![], &calls);
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(cb));
        assert_eq!(r.code, 0, "{}", r.stderr);
        assert!(!delivered(&r, "demo"));
        assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    }
    assert!(!rig.paths.approvals_file.exists());
    assert_eq!(std::fs::read(rig.paths.plugin_store.join("manifest.json")).unwrap(), manifest);
    assert_eq!(*calls.lock().unwrap(), [vec![id("mk:demo")], vec![id("mk:demo")]]);
}

#[test] // item 43: a launch with no callback prints the exact line, for both clients
fn launch_approval_not_interactive_prints_the_exact_line() {
    let _g = serial();
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |_| {});
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    assert!(!rig.paths.approvals_file.exists());
}

#[test] // item 44, focus 133: only a plugin that the gate holds back for approval, in id order
fn launch_approval_asks_only_for_a_plugin_that_needs_approval() {
    let _g = serial();
    let rig = harness::rig();
    let p = &rig.paths;
    code(p, "mk", "off", "echo off\n");
    stage_as(p, "mk", "plain", &[("skills/hello/SKILL.md", "---\nname: hello\ndescription: d\n---\nbody\n")], None, "mk");
    let ok = code(p, "mk", "ok", "echo ok\n");
    approve_in(&p.approvals_file, "mk", "ok", &ok).unwrap();
    let pre = code(p, "team", "pre", "echo pre\n");
    code(p, "mk", "changed", "echo changed\n");
    std::fs::write(p.plugin_store.join("mk/changed/1.0.0/scripts/run.sh"), "echo edited\n").unwrap();
    code(p, "mk", "zygo", "echo zygo\n");
    stage_as(p, "other", "x", &[("scripts/run.sh", "echo x\n")], None, "elsewhere");
    code(p, "mk", "a", "echo a\n");
    code(p, "mk", "b", "echo b\n");
    let users = format!(
        "{}[[marketplace]]\nname = \"other\"\nsource = \"/x/other\"\nref = \"v1\"\ndefault_on = [\"x\"]\n[plugins]\ndisable = [\"mk:off\"]\n",
        mk_on(&["off", "plain", "ok", "changed", "absent", "zygo", "a", "b"])
    );
    let team = format!(
        "[[marketplace]]\nname = \"team\"\nsource = \"/x/team\"\nref = \"v1\"\ndefault_on = [\"pre\"]\napprovals = [{{ plugin = \"pre\", digest = \"{pre}\" }}]\n"
    );
    user(&rig, &users);
    let cfg = load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: Some(team.parse().unwrap()) }, builtin()).unwrap();
    let sel = selection(&cfg, None);
    assert!(sel.selected.contains(&id("mk:absent")) && sel.selected.contains(&id("team:pre")), "{:?}", sel.selected);
    // A team `approvals` row pre-approves nothing (PH§6.11): `team:pre` needs approval too.
    assert_eq!(needs_approval(p, &sel, far()), [id("mk:a"), id("mk:b"), id("team:pre")]);
    // One launch: one call with both ids; "yes" for the first.
    let (cb, calls) = recording(p, 1, vec![]);
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(cb));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(*calls.lock().unwrap(), [vec![id("mk:a"), id("mk:b")]]);
    assert!(delivered(&r, "a") && !delivered(&r, "b"), "{:?}", r.cap.plugins.keys());
    assert!(!r.stderr.contains("approve mk:a"), "{}", r.stderr);
    assert_eq!(count(&r.stderr, "plugin mk:b: code needs approval; run zygo plugins approve mk:b"), 1, "{}", r.stderr);
}

#[test] // item 46: a failure line of the callback, and the launch goes on
fn launch_approval_failure_line_and_the_launch_goes_on() {
    let _g = serial();
    // (i) The store entry changes during the wait.
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let changed = "zygo: store changed while waiting; run zygo plugins approve mk:demo again".to_string();
    let p = rig.paths.clone();
    let line = changed.clone();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.approve = Some(Box::new(move |_: &[PluginId], _: &Selection| {
            code(&p, "mk", "demo", "echo two\n");
            vec![line.clone()]
        }))
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.argv.is_empty(), "the agent did not start");
    assert_eq!(count(&r.stderr, &changed), 1, "{}", r.stderr);
    assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    assert!(!rig.paths.approvals_file.exists());
    // (ii) An invalid approvals file: its bytes stay.
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    std::fs::create_dir_all(rig.paths.approvals_file.parent().unwrap()).unwrap();
    std::fs::write(&rig.paths.approvals_file, "[[approval]\n").unwrap();
    let invalid = format!("zygo: {}: invalid approvals file", rig.paths.approvals_file.display());
    let line = invalid.clone();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(Box::new(move |_: &[PluginId], _: &Selection| vec![line.clone()])));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(!r.cap.argv.is_empty(), "the agent did not start");
    assert_eq!(count(&r.stderr, &invalid), 1, "{}", r.stderr);
    assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    assert_eq!(std::fs::read(&rig.paths.approvals_file).unwrap(), b"[[approval]\n");
}

#[test] // focus 133, PS§6.11: no callback is no call; a callback with nothing to ask is never called
fn launch_approval_none_makes_no_call() {
    let _g = serial();
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| assert!(o.approve.is_none()));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(count(&r.stderr, DEMO_LINE), 1, "{}", r.stderr);
    let rig = harness::rig();
    let d = code(&rig.paths, "mk", "demo", "echo one\n");
    approve_in(&rig.paths.approvals_file, "mk", "demo", &d).unwrap();
    user(&rig, &mk_on(&["demo"]));
    let (cb, calls) = recording(&rig.paths, 0, vec![]);
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.approve = Some(cb));
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert!(delivered(&r, "demo"));
    assert!(calls.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test] // item 46: a stop signal recorded when the answer returns ends the launch with 128 + the signal
fn launch_approval_stop_signal_at_the_answer_ends_the_launch() {
    let _g = serial();
    let rig = harness::rig();
    code(&rig.paths, "mk", "demo", "echo one\n");
    user(&rig, &mk_on(&["demo"]));
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.approve = Some(Box::new(|_: &[PluginId], _: &Selection| {
            // SAFETY: `raise` with a plain signal number; the launcher's handler records it and does not end the process.
            unsafe { libc::raise(libc::SIGTERM) };
            vec![]
        }))
    });
    assert_eq!(r.code, 128 + libc::SIGTERM, "{}", r.stderr);
    assert!(r.cap.argv.is_empty(), "the agent started");
    assert!(!rig.paths.approvals_file.exists());
    assert_eq!(count(&r.stderr, DEMO_LINE), 0, "{}", r.stderr);
}
