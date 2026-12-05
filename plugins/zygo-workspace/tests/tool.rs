//! The tool `workspace_down` of the plugin on a test host: the gate of the list, the arguments, the state read and
//! the result of `zygo down` (AU65; PH-23).

use std::cell::{Cell, RefCell};
use std::path::Path;

use zygo_workspace::tool::{call, list, DESCRIPTION, INPUT_SCHEMA, NAME};
use zygo_workspace::{Host, Member, Output, UNKNOWN_STATUS};

const WS_ID: &str = "0123456789abcdef";

/// A new empty folder under the system temp folder, removed on drop (the plugin workspace has no `tempfile`).
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tempdir() -> TempDir {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let p = std::env::temp_dir().join(format!("zygo-workspace-{}-{nanos}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&p).unwrap();
    TempDir(p)
}

/// A test host: the member, the result of the `zygo` run, the time it takes, and the runs it saw.
struct Fake {
    member: Option<Member>,
    result: Result<Output, String>,
    took_ms: u64,
    clock: Cell<u64>,
    runs: RefCell<Vec<(Vec<String>, Vec<(String, String)>, u64)>>,
    toggle: bool,
}

impl Fake {
    fn new(direct: bool) -> Fake {
        Fake {
            member: Some(Member { workspace: WS_ID.into(), pane: "kabcdefgh".into(), direct }),
            result: Ok(Output { status: 0, stdout: b"zygo: down started; end your turn\n".to_vec(), stderr: Vec::new() }),
            took_ms: 10,
            clock: Cell::new(1000),
            runs: RefCell::new(Vec::new()),
            toggle: true,
        }
    }
}

impl Host for Fake {
    fn member(&self) -> Option<Member> {
        self.member.clone()
    }
    fn session_id(&self) -> String {
        "s".into()
    }
    fn workspace_path(&self) -> String {
        "/state".into()
    }
    fn run_zygo(&self, args: &[String], set_env: &[(String, String)], timeout_ms: u64) -> Result<Output, String> {
        self.runs.borrow_mut().push((args.to_vec(), set_env.to_vec(), timeout_ms));
        self.clock.set(self.clock.get() + self.took_ms);
        self.result.clone()
    }
    fn monotonic_ms(&self) -> u64 {
        self.clock.get()
    }

    fn toggle_on(&self, key: &str) -> bool {
        key == "workspace_tool" && self.toggle
    }
}

/// A valid `workspace.json` of `WS_ID` with the name `name` under `root`.
fn state(root: &Path, name: &str) {
    let dir = root.join(WS_ID);
    std::fs::create_dir_all(&dir).unwrap();
    let text = format!(
        r#"{{"version":1,"id":"{WS_ID}","name":"{name}","common_dir":"/r/.git","main_root":"/r","tmux_session":"zygo-{name}","loadout":"solo","phase":"up","phase_since":1}}"#
    );
    std::fs::write(dir.join("workspace.json"), text).unwrap();
}

#[test]
fn a_pane_member_gets_the_tool_and_a_direct_member_or_no_member_none() {
    let d = list(&Fake::new(false));
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].name, d[0].description, d[0].input_schema), (NAME, DESCRIPTION, INPUT_SCHEMA));
    assert!(list(&Fake::new(true)).is_empty());
    let none = Fake { member: None, ..Fake::new(false) };
    assert!(list(&none).is_empty());
}

#[test]
fn the_call_runs_down_with_the_name_after_double_dash_and_zygo_session() {
    let t = tempdir();
    state(t.path(), "app");
    let h = Fake::new(false);
    assert_eq!(call(&h, t.path(), NAME, "{}"), Ok("zygo: down started; end your turn".into()));
    assert_eq!(call(&h, t.path(), NAME, r#"{"now":true}"#), Ok("zygo: down started; end your turn".into()));
    assert_eq!(call(&h, t.path(), NAME, r#"{"now":false}"#), Ok("zygo: down started; end your turn".into()));
    let runs = h.runs.borrow();
    let argv: Vec<Vec<String>> = runs.iter().map(|r| r.0.clone()).collect();
    assert_eq!(argv, [vec!["down", "--", "app"], vec!["down", "--now", "--", "app"], vec!["down", "--", "app"]]);
    assert!(runs.iter().all(|r| r.1 == [("ZYGO_SESSION".to_string(), "s".to_string())] && r.2 == 5000));
}

#[test]
fn argument_errors_are_marked_invalid_params() {
    let t = tempdir();
    state(t.path(), "app");
    let h = Fake::new(false);
    assert_eq!(call(&h, t.path(), NAME, r#"{"wait":true}"#), Err("Invalid params: unknown key `wait`; the only key is `now`".into()));
    assert_eq!(call(&h, t.path(), NAME, r#"{"now":"yes"}"#), Err("Invalid params: now must be true or false".into()));
    for bad in [r#"{"now":true,"all":true}"#, r#"{"now":1}"#, r#"{"now":null}"#, "[]"] {
        assert!(call(&h, t.path(), NAME, bad).unwrap_err().starts_with("Invalid params: "), "{bad}");
    }
    assert!(h.runs.borrow().is_empty());
}

#[test]
fn a_missing_or_bad_state_names_the_id_and_runs_nothing() {
    let t = tempdir();
    let h = Fake::new(false);
    assert_eq!(call(&h, t.path(), NAME, "{}"), Err(format!("zygo: workspace {WS_ID} has no state")));
    let dir = t.path().join(WS_ID);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("workspace.json"), b"{broken").unwrap();
    let m = call(&h, t.path(), NAME, "{}").unwrap_err();
    assert!(m.starts_with(&format!("zygo: workspace {WS_ID}: /state/{WS_ID}/workspace.json: ")), "{m}");
    assert!(!m.contains("broken"), "{m}");
    // A state of another id copied into this folder.
    std::fs::write(dir.join("workspace.json"), br#"{"version":1,"id":"fedcba9876543210","name":"app","common_dir":"/r/.git","main_root":"/r","tmux_session":"zygo-app","loadout":"solo","phase":"up","phase_since":1}"#).unwrap();
    let m = call(&h, t.path(), NAME, "{}").unwrap_err();
    assert!(m.ends_with(": invalid id"), "{m}");
    // A newer form is not invalid (AU29).
    std::fs::write(dir.join("workspace.json"), br#"{"version":9}"#).unwrap();
    assert_eq!(call(&h, t.path(), NAME, "{}"), Err(format!("zygo: workspace {WS_ID}: workspace state is from a newer zygo; run zygo update")));
    let bad = Fake { member: Some(Member { workspace: "bad".into(), pane: "kabcdefgh".into(), direct: false }), ..Fake::new(false) };
    assert!(call(&bad, t.path(), NAME, "{}").unwrap_err().starts_with("zygo: workspace bad: "));
    assert!(h.runs.borrow().is_empty());
    assert!(bad.runs.borrow().is_empty());
}

#[test]
fn the_result_of_down_maps_as_today() {
    let t = tempdir();
    state(t.path(), "app");
    let out = |status: i32, o: &str, e: &str| Ok(Output { status, stdout: o.as_bytes().to_vec(), stderr: e.as_bytes().to_vec() });
    let with = |result: Result<Output, String>, took_ms: u64| call(&Fake { result, took_ms, ..Fake::new(false) }, t.path(), NAME, "{}");
    assert_eq!(with(out(1, "", "zygo: workspace app is not up\n"), 10), Err("zygo: workspace app is not up".into()));
    assert_eq!(with(out(1, "out", "err\n"), 10), Err("out\nerr".into()));
    assert_eq!(with(out(3, "", ""), 10), Err("zygo: down exited with exit status: 3".into()));
    assert_eq!(with(Err("exec zygo: past the time limit of 5000 ms; stopped".into()), 5000), Err("zygo: down did not return within 5 s".into()));
    assert_eq!(with(Err("exec zygo: cannot start: No such file".into()), 1), Err("zygo: down cannot start: No such file".into()));
    let held = "zygo: a process of down still held its output after 5 s and was stopped";
    assert_eq!(with(out(0, "zygo: down started; end your turn\n", ""), 5000), Ok(format!("zygo: down started; end your turn\n{held}")));
    assert_eq!(with(out(3, "zygo: workspace app is not up\n", ""), 5001), Err(format!("zygo: workspace app is not up\n{held}")));
    let left = "zygo: a process of down still held its output after 5 s and was left running";
    assert_eq!(with(out(UNKNOWN_STATUS, "x", ""), 5000), Ok(format!("x\n{left}")));
    assert_eq!(with(out(UNKNOWN_STATUS, "zygo: down started; end your turn\n", ""), 10), Ok("zygo: down started; end your turn".into()));
    let big = out(0, &"a".repeat(100_000), &"b".repeat(100_000));
    assert_eq!(with(big, 10), Ok(format!("{}\n{}", "a".repeat(64 * 1024), "b".repeat(64 * 1024))));
}

#[test]
fn a_name_that_starts_with_a_dash_is_passed_after_double_dash() {
    let t = tempdir();
    for name in ["-x", "--all", "-", "--"] {
        state(t.path(), name);
        let h = Fake::new(false);
        assert_eq!(call(&h, t.path(), NAME, "{}"), Ok("zygo: down started; end your turn".into()), "{name}");
        assert_eq!(h.runs.borrow()[0].0, ["down", "--", name]);
    }
}

/// D21: the tool is listed only while the `[features]` key `workspace_tool` is on; the plugin has no toggle of its own.
#[test]
fn the_tool_is_listed_only_with_the_toggle_on() {
    let mut f = Fake::new(false);
    assert_eq!(list(&f).len(), 1);
    f.toggle = false;
    assert_eq!(list(&f), Vec::new());
}
