//! PS§6.11: the approval callback of the CLI (PS§13 items 41 to 44, 46; the question and its answer). The store is
//! staged with no git; the answer comes from a buffer, the prompt goes to a buffer. No terminal, no network, no
//! process-environment change, no timing assertion.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, Cursor, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use zygo::cmd::client::launch_callback;
use zygo::cmd::plugins::{run_term, AnswerIo};
use zygo::cmd::verbs::VerbCtx;
use zygo::cmd::{approval_callback, interactive_launch};
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_plugins::select::{selection, PluginId, Selection};
use zygo_plugins::store::{self, Origin, PinEntry};
use zygo_plugins::sync::SyncOpts;

const SD: &str = "zygo:structured-dialog";
const ACT: &str = "[[marketplace]]\nname = \"zygo\"\nsource = \"/x/zygo\"\nref = \"v1\"\ndefault_on = [\"act-lite\"]\n";
const MK: &str = "[[marketplace]]\nname = \"mk\"\nsource = \"/x/mk\"\nref = \"v1\"\ndefault_on = [\"demo\", \"a\", \"b\"]\n";

fn far() -> Instant {
    Instant::now() + Duration::from_secs(3600)
}

fn id(s: &str) -> PluginId {
    s.parse().unwrap()
}

fn paths(t: &TempDir) -> Paths {
    let r = t.path();
    Paths {
        config_file: r.join("config.toml"),
        cache_dir: r.join("cache"),
        data_dir: r.join("data"),
        sessions_dir: r.join("cache/sessions"),
        marketplaces_dir: r.join("cache/marketplaces"),
        plugin_store: r.join("data/plugins"),
        approvals_file: r.join("data/approvals.toml"),
        usage_db: r.join("data/usage.db"),
    }
}

/// Stages `<mk>:<name>` with `files` and `.claude-plugin/plugin.json`, records it with the source `/x/<mk>` and
/// `origin` = `repo` (then the digest of the external check, as `store::inspect` checks it).
fn stage(p: &Paths, mk: &str, name: &str, files: &[(&str, &str)], repo: Option<&str>) {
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
    if e.origin.is_some() {
        let modes: HashMap<String, String> = e.files.keys().map(|k| (k.clone(), "100644".to_string())).collect();
        e.digest = zygo_plugins::check::check_external(&store::entry_dir(&p.plugin_store, &e), far(), Some(modes)).digest;
    }
    let mut m = store::read_manifest(&p.plugin_store).unwrap().unwrap_or_default();
    m.marketplaces.insert(mk.into(), PinEntry { source: format!("/x/{mk}"), ..Default::default() });
    m.plugins.retain(|x| !(x.marketplace == e.marketplace && x.plugin == e.plugin));
    m.plugins.push(e);
    store::write_manifest(&p.plugin_store, &m).unwrap();
}

fn code(p: &Paths, name: &str, body: &str) {
    stage(p, "mk", name, &[("scripts/run.sh", body)], None);
}

fn default_style(p: &Paths) {
    stage(p, "zygo", "structured-dialog", &[("output-styles/a.md", "A.\n")], Some("act101-ai/structured-dialog"));
}

/// The built-in layer of a case: `ACT` for the default fixture, else none.
fn builtin_of(sd: bool) -> toml::Table {
    if sd {
        ACT.parse().unwrap()
    } else {
        toml::Table::new()
    }
}

/// The selection of the user config `MK` over `builtin`.
fn sel_of(p: &Paths, builtin: toml::Table) -> Selection {
    std::fs::create_dir_all(p.config_file.parent().unwrap()).unwrap();
    std::fs::write(&p.config_file, MK).unwrap();
    selection(&load_with_builtin(&LoadContext { paths: p.clone(), repo: None, team: None }, builtin).unwrap(), None)
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);
impl Write for Shared {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Shared {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

fn io(input: impl BufRead + Send + 'static, prompt: &Shared, stop: impl Fn() -> bool + Send + 'static) -> AnswerIo {
    AnswerIo { input: Box::new(input), prompt: Box::new(prompt.clone()), stop: Box::new(stop) }
}

fn text(s: &str) -> Cursor<Vec<u8>> {
    Cursor::new(s.as_bytes().to_vec())
}

/// Calls `on_read` once, before the first byte is read; then sets `read` when a byte is consumed.
struct Hooked {
    on_read: Option<Box<dyn FnMut() + Send>>,
    text: Cursor<Vec<u8>>,
    read: Arc<AtomicBool>,
}
impl Hooked {
    fn hook(&mut self) {
        if let Some(mut f) = self.on_read.take() {
            f();
        }
    }
}
impl Read for Hooked {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.hook();
        self.text.read(b)
    }
}
impl BufRead for Hooked {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.hook();
        self.text.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.read.store(true, Ordering::SeqCst);
        self.text.consume(n)
    }
}

fn manifest(p: &Paths) -> Vec<u8> {
    std::fs::read(p.plugin_store.join("manifest.json")).unwrap()
}

#[test] // item 41, focus 133: "yes" at a launch writes the bytes that `zygo plugins approve` writes
fn launch_approval_yes_writes_the_bytes_of_the_verb() {
    for (case, sd, plugin) in [("default fixture", true, SD), ("plugin with code", false, "mk:demo")] {
        let t = tempfile::tempdir().unwrap();
        let p = paths(&t);
        if sd {
            default_style(&p);
        } else {
            code(&p, "demo", "echo one\n");
        }
        let sel = sel_of(&p, builtin_of(sd));
        let prompt = Shared::default();
        let cb = launch_callback(p.clone(), io(text("y\n"), &prompt, || false));
        let lines = cb(&[id(plugin)], &sel);
        assert_eq!(lines.len(), 1, "{case}: {lines:?}");
        assert!(lines[0].starts_with(&format!("approved {plugin} ")), "{case}: {lines:?}");
        let shown = prompt.text();
        assert!(shown.contains("code ") && shown.matches(&format!("approve {plugin}")).count() == 1, "{case}: {shown}");
        let a = std::fs::read(&p.approvals_file).unwrap();
        std::fs::remove_file(&p.approvals_file).unwrap();
        let ctx = VerbCtx { slash: false, save: false, session_dir: None, paths: p.clone() };
        let args = vec!["approve".to_string(), plugin.to_string()];
        let opts = SyncOpts::default();
        let mut out = vec![];
        run_term(&ctx, &args, None, Some(builtin_of(sd)), &mut text("y\n"), &mut out, &opts, true).unwrap();
        assert_eq!(std::fs::read(&p.approvals_file).unwrap(), a, "{case}");
    }
}

#[test] // item 42: `n`, an empty line and the end of the input write nothing
fn launch_approval_no_empty_and_end_of_input_write_nothing() {
    for answer in ["n\n", "\n", ""] {
        let t = tempfile::tempdir().unwrap();
        let p = paths(&t);
        code(&p, "demo", "echo one\n");
        let sel = sel_of(&p, builtin_of(false));
        let before = manifest(&p);
        let prompt = Shared::default();
        let lines = launch_callback(p.clone(), io(text(answer), &prompt, || false))(&[id("mk:demo")], &sel);
        assert!(lines.is_empty(), "{answer:?}: {lines:?}");
        assert!(!p.approvals_file.exists(), "{answer:?}");
        assert_eq!(manifest(&p), before, "{answer:?}");
        assert_eq!(prompt.text().matches("approve mk:demo? [y/N] ").count(), 1, "{answer:?}");
    }
}

#[test] // item 43, focus 132: a launch that is not interactive makes no stream and reads nothing
fn launch_approval_not_interactive_never_reads() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t);
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let none = |_: &str| -> Option<OsString> { None };
    let session = |k: &str| (k == "ZYGO_SESSION").then(OsString::new);
    let pane = |k: &str| (k == "ZYGO_WORKSPACE").then(|| OsString::from("w"));
    let spec = |id: &str| -> &'static ClientSpec { id.parse::<Agent>().unwrap().spec() };
    let (cc, oc) = (spec("claude-code"), spec("opencode"));
    type Case<'a> = (&'a str, &'a ClientSpec, Vec<String>, &'a dyn Fn(&str) -> Option<OsString>, bool);
    let cases: [Case; 7] = [
        ("no terminal", cc, s(&[]), &none, false),
        ("Claude Code -p", cc, s(&["-p", "x"]), &none, true),
        ("Claude Code --print", cc, s(&["--print"]), &none, true),
        // Review finding F2: OpenCode's print mode is the subcommand `run`.
        ("OpenCode run", oc, s(&["run", "task"]), &none, true),
        ("OpenCode --log-level debug run", oc, s(&["--log-level", "debug", "run", "task"]), &none, true),
        ("ZYGO_SESSION empty", cc, s(&[]), &session, true),
        ("ZYGO_WORKSPACE", oc, s(&[]), &pane, true),
    ];
    for (case, spec, args, env, tty) in cases {
        assert!(!interactive_launch(spec, &args, env, tty), "{case}");
        assert!(approval_callback(spec, &args, env, tty, p.clone(), || panic!("io made")).is_none(), "{case}");
    }
    // Review finding F2: OpenCode's `-p` is `--password`, not print mode; Claude Code's `run` is a prompt.
    for (case, spec, args) in
        [("no args", cc, s(&[])), ("no args", oc, s(&[])), ("OpenCode -p", oc, s(&["-p", "x"])), ("Claude Code run", cc, s(&["run"]))]
    {
        assert!(interactive_launch(spec, &args, &none, true), "{case} {}", spec.id);
    }
    let panics = || {
        struct Never;
        impl Read for Never {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                panic!("read")
            }
        }
        io(std::io::BufReader::new(Never), &Shared::default(), || false)
    };
    assert!(approval_callback(cc, &[], &none, true, p.clone(), panics).is_some());
}

#[test] // item 46, focus 134: a store change and an invalid approvals file give one `zygo:` line
fn launch_approval_store_change_and_invalid_file_give_one_zygo_line() {
    // (i) The store entry changes during the wait.
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t);
    code(&p, "demo", "echo one\n");
    let sel = sel_of(&p, builtin_of(false));
    let q = p.clone();
    let input = Hooked { on_read: Some(Box::new(move || code(&q, "demo", "echo two\n"))), text: text("y\n"), read: Arc::default() };
    let lines = launch_callback(p.clone(), io(input, &Shared::default(), || false))(&[id("mk:demo")], &sel);
    assert_eq!(lines, ["zygo: store changed while waiting; run zygo plugins approve mk:demo again"]);
    assert!(!p.approvals_file.exists());
    // (ii) An invalid approvals file: its bytes stay.
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t);
    code(&p, "demo", "echo one\n");
    let sel = sel_of(&p, builtin_of(false));
    std::fs::create_dir_all(p.approvals_file.parent().unwrap()).unwrap();
    std::fs::write(&p.approvals_file, "[[approval]\n").unwrap();
    let lines = launch_callback(p.clone(), io(text("y\n"), &Shared::default(), || false))(&[id("mk:demo")], &sel);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("zygo: ") && lines[0].contains("invalid approvals file") && !lines[0].contains('\n'), "{lines:?}");
    assert_eq!(std::fs::read(&p.approvals_file).unwrap(), b"[[approval]\n");
}

#[test] // items 44, 46: two questions in id order; a stop signal with the answer writes no row and asks no more
fn launch_approval_stop_at_the_answer_writes_no_row() {
    // (i) `y` then `n`, no stop.
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t);
    code(&p, "a", "echo a\n");
    code(&p, "b", "echo b\n");
    let sel = sel_of(&p, builtin_of(false));
    let prompt = Shared::default();
    let lines = launch_callback(p.clone(), io(text("y\nn\n"), &prompt, || false))(&[id("mk:a"), id("mk:b")], &sel);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let shown = prompt.text();
    let (qa, qb) = (shown.find("approve mk:a? [y/N] ").unwrap(), shown.find("approve mk:b? [y/N] ").unwrap());
    assert!(qa < qb, "{shown}");
    let rows: toml::Table = std::fs::read_to_string(&p.approvals_file).unwrap().parse().unwrap();
    let rows = rows["approval"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["plugin"].as_str(), Some("a"));
    // (ii) A stop signal is recorded when the first answer is read.
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t);
    code(&p, "a", "echo a\n");
    code(&p, "b", "echo b\n");
    let sel = sel_of(&p, builtin_of(false));
    let read = Arc::new(AtomicBool::new(false));
    let input = Hooked { on_read: None, text: text("y\nn\n"), read: read.clone() };
    let prompt = Shared::default();
    let lines = launch_callback(p.clone(), io(input, &prompt, move || read.load(Ordering::SeqCst)))(&[id("mk:a"), id("mk:b")], &sel);
    assert!(lines.is_empty(), "{lines:?}");
    assert!(!p.approvals_file.exists());
    assert!(!prompt.text().contains("approve mk:b"), "{}", prompt.text());
}
