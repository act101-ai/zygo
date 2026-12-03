//! H2: the workspace phase of the status line HUD (H§7.6, AU25; H§14 #36). Each test passes its environment as a
//! closure and its own `Paths` under a temp directory: no test changes the process environment.

use std::ffi::OsString;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::statusline::Settings;
use zygo_hooks::statusline::data::collect;
use zygo_hooks::statusline::phase::{member_read, start, MemberRead};
use zygo_hooks::statusline::phase::{read, valid_ws_id};
use zygo_hooks::statusline::render::{ColorMode, HudData, IconSet, RenderEnv};

/// SL-3: the render with the default settings, the form that the tests of SL-2 call.
fn render(d: &HudData, env: &RenderEnv) -> String {
    zygo_hooks::statusline::render::render(d, env, &Settings::default())
}

const ID: &str = "0123456789abcdef";
const DRAINING: &[u8] = br#"{"version":1,"phase":"draining"}"#;

/// A session directory `<tmp>/sessions/S1` with a token and no `view.json`.
struct Fx {
    t: TempDir,
    dir: PathBuf,
}

impl Fx {
    fn new() -> Fx {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("sessions").join("S1");
        let sd = SessionDir::new(dir.clone());
        sd.create().unwrap();
        sd.write_token("tok").unwrap();
        Fx { t, dir }
    }

    /// `workspaces_dir()` is `<tmp>/data/state/workspaces`.
    fn paths(&self) -> Paths {
        let (cache_dir, data_dir) = (self.t.path().join("cache"), self.t.path().join("data"));
        Paths {
            config_file: self.t.path().join("config.toml"),
            sessions_dir: self.t.path().join("sessions"),
            marketplaces_dir: cache_dir.join("marketplaces"),
            plugin_store: data_dir.join("plugins"),
            approvals_file: data_dir.join("approvals.toml"),
            usage_db: data_dir.join("usage.db"),
            cache_dir,
            data_dir,
        }
    }

    /// Writes `view.json`: a member of `ws_id`, or no membership marker.
    fn view(&self, ws_id: Option<&str>) {
        let workspace = ws_id.map(|id| ViewWorkspace {
            member: Member { ws_id: id.into(), pane: "kabcd2345".into(), ..Default::default() },
            resume_note: None,
            ..Default::default()
        });
        SessionView { session: "S1".into(), workspace, ..Default::default() }.save(&SessionDir::new(self.dir.clone())).unwrap();
    }

    /// Writes `<workspaces_dir>/<id>/workspace.json` with no check of `id`; gives the file path.
    fn state(&self, id: &str, body: &[u8]) -> PathBuf {
        let dir = self.paths().workspaces_dir().join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("workspace.json");
        std::fs::write(&path, body).unwrap();
        path
    }

    fn env(&self) -> impl Fn(&str) -> Option<OsString> + use<> {
        let dir = self.dir.clone();
        move |key: &str| (key == "ZYGO_SESSION_DIR").then(|| dir.clone().into_os_string())
    }

    fn read(&self) -> Option<String> {
        read(&self.paths(), &self.env())
    }
}

/// A valid state file of exactly `len` bytes.
fn padded(len: usize) -> Vec<u8> {
    let (head, tail) = (r#"{"version":1,"phase":"draining","pad":""#, r#""}"#);
    format!("{head}{}{tail}", "x".repeat(len - head.len() - tail.len())).into_bytes()
}

#[test] // WS§5, WS AU84: the cases of `validators_follow_au84` in `crates/zygo-workspace/tests/identity.rs`
fn ws_id_rule_equals_the_w1_rule() {
    assert!(valid_ws_id("0123456789abcdef"));
    for bad in ["", "abc", "0123456789abcde", "0123456789abcdef0", "0123456789ABCDEF", "0123456789abcdeg", "0123456789abcdef\n"] {
        assert!(!valid_ws_id(bad), "{bad:?}");
    }
    // The values of H§14 #36, path parts, and 16 bytes that are not 16 characters.
    for bad in ["../x", "ABC", "..", "/", "0123456789abcde/", "0123456789abcd\u{e9}"] {
        assert!(!valid_ws_id(bad), "{bad:?}");
    }
}

#[test] // H§7.6; AU25: read fresh on each call
fn member_session_gives_the_phase_of_the_file() {
    let fx = Fx::new();
    fx.view(Some(ID));
    for phase in ["building", "up", "draining", "stopping", "down", "other"] {
        fx.state(ID, format!(r#"{{"version":1,"phase":"{phase}"}}"#).as_bytes());
        assert_eq!(fx.read().as_deref(), Some(phase));
    }
}

#[test] // WS AU78: a field that the reader does not know does not stop the read
fn extra_fields_are_ignored() {
    let fx = Fx::new();
    fx.view(Some(ID));
    let full = serde_json::json!({
        "version": 1, "id": ID, "name": "my-repo", "common_dir": "/r/.git", "main_root": "/r",
        "tmux_session": "zygo-my-repo", "loadout": "default", "phase": "stopping", "phase_since": 1_800_000_000u64,
        "down_all": false, "windows": [], "panes": [], "members": {}, "future": { "a": [1, 2] }
    });
    fx.state(ID, full.to_string().as_bytes());
    assert_eq!(fx.read().as_deref(), Some("stopping"));
}

#[test]
fn non_member_session_gives_none() {
    let fx = Fx::new();
    fx.state(ID, DRAINING);
    // No `view.json`.
    assert_eq!(fx.read(), None);
    // A `view.json` with no membership marker.
    fx.view(None);
    assert_eq!(fx.read(), None);
    // A member, but `ZYGO_SESSION_DIR` is not set or is empty.
    fx.view(Some(ID));
    assert_eq!(read(&fx.paths(), &|_: &str| None), None);
    assert_eq!(read(&fx.paths(), &|key: &str| (key == "ZYGO_SESSION_DIR").then(OsString::new)), None);
    assert_eq!(fx.read().as_deref(), Some("draining"));
}

#[test] // AU25, WS AU84: the id check comes before the path
fn hostile_ws_id_gives_none_and_reads_no_file() {
    let fx = Fx::new();
    fx.state(ID, DRAINING);
    fx.view(Some(ID));
    assert_eq!(fx.read().as_deref(), Some("draining"));
    let abs = fx.t.path().join("abs");
    let hostile = ["..", "../x", "", "ABC", "0123456789abcdef0", "0123456789ABCDEF", "0123456789abcdef/../0123456789abcdef", abs.to_str().unwrap()];
    for id in hostile {
        // The file that a join of `id` with no check reads.
        fx.state(id, DRAINING);
        fx.view(Some(id));
        assert_eq!(fx.read(), None, "{id:?}");
    }
}

#[test]
fn missing_file_gives_none() {
    let fx = Fx::new();
    fx.view(Some(ID));
    assert_eq!(fx.read(), None);
    assert!(!fx.paths().workspaces_dir().exists());
}

#[test]
fn bad_content_gives_none() {
    let fx = Fx::new();
    fx.view(Some(ID));
    for body in [
        "",
        "not json",
        "[]",
        "\"x\"",
        r#"{"version":1}"#,
        r#"{"phase":"draining"}"#,
        r#"{"version":1,"phase":7}"#,
        r#"{"version":1,"phase":"draining""#,
    ] {
        fx.state(ID, body.as_bytes());
        assert_eq!(fx.read(), None, "{body:?}");
    }
    // `workspace.json` is a directory.
    let path = fx.state(ID, DRAINING);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(fx.read(), None);
}

#[cfg(unix)]
#[test] // C6: a `workspace.json` that is a FIFO with no writer is not opened, so the reader does not wait
#[ignore = "timing: waits at most 5 s for the reader on a helper thread"]
fn fifo_gives_none_and_does_not_wait() {
    let fx = Fx::new();
    fx.view(Some(ID));
    let path = fx.state(ID, DRAINING);
    std::fs::remove_file(&path).unwrap();
    let c_path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: `c_path` is a valid NUL-terminated string that lives for the whole call.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (paths, env) = (fx.paths(), fx.env());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(read(&paths, &env)));
    // An open of the FIFO waits for a writer, and this test has none: a reader that opens it gives no answer.
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(None));
}

#[cfg(unix)]
#[test] // C6: the check is on the opened handle, so a FIFO that has a writer and a valid state file is not read
#[ignore = "timing: waits at most 5 s for the reader on a helper thread"]
fn fifo_with_a_writer_and_valid_content_gives_none() {
    use std::io::Write;

    let fx = Fx::new();
    fx.view(Some(ID));
    let path = fx.state(ID, DRAINING);
    assert_eq!(fx.read().as_deref(), Some("draining"));
    std::fs::remove_file(&path).unwrap();
    let c_path = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: `c_path` is a valid NUL-terminated string that lives for the whole call.
    assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    // An open for read and write does not wait. The handle stays open, so the FIFO has a writer and its data.
    let mut writer = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    writer.write_all(DRAINING).unwrap();
    let (paths, env) = (fx.paths(), fx.env());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(read(&paths, &env)));
    // The open does not wait here (the FIFO has a writer). A reader with no check of the handle reads the FIFO:
    // without `O_NONBLOCK` it gets the bytes, then waits for more.
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(None));
    drop(writer);
}

#[test] // AU25: a `version` other than 1 is not read (WS AU29)
fn other_version_gives_none() {
    let fx = Fx::new();
    fx.view(Some(ID));
    for version in ["2", "0", "\"1\"", "1.5", "-1", "4294967297"] {
        fx.state(ID, format!(r#"{{"version":{version},"phase":"draining"}}"#).as_bytes());
        assert_eq!(fx.read(), None, "{version}");
    }
}

#[test] // The bound is 64 KiB, the value of `STDIN_CAP` (AU24)
fn file_over_64_kib_gives_none() {
    let fx = Fx::new();
    fx.view(Some(ID));
    fx.state(ID, &padded(64 * 1024));
    assert_eq!(fx.read().as_deref(), Some("draining"));
    fx.state(ID, &padded(64 * 1024 + 1));
    assert_eq!(fx.read(), None);
    fx.state(ID, &padded(10 * 1024 * 1024));
    assert_eq!(fx.read(), None);
}

// ---- H§14 #36: `collect`, then `render` ----

const STRIPE: &str = "\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m ";
const LOGO: &str = "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}";
const BRANCH: &str = "\u{e0a0}";
const TMUX: &str = "\u{ebc8}";

/// One `collect`: stdin `cwd` = `<tmp>/plain` (outside every repository), `ZYGO_WORK=branch:main`, no proxy.
fn hud(fx: &Fx) -> HudData {
    let plain = fx.t.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let stdin = serde_json::json!({ "cwd": plain }).to_string().into_bytes();
    let dir = fx.dir.clone();
    let env = move |key: &str| match key {
        "ZYGO_SESSION_DIR" => Some(dir.clone().into_os_string()),
        "ZYGO_WORK" => Some(OsString::from("branch:main")),
        _ => None,
    };
    collect(Box::new(Cursor::new(stdin)), &fx.dir, &fx.paths(), &env, Instant::now() + Duration::from_secs(10), &|_, _| false)
}

/// Nerd icons, with color.
fn ansi(d: &HudData, width: u16) -> String {
    render(d, &RenderEnv { icons: IconSet::Nerd, color: ColorMode::Ansi256, width, force_panic: false })
}

/// `s` without its SGR sequences.
fn strip(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\x1b') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        rest = &rest[rest.find('m').map_or(rest.len(), |m| m + 1)..];
    }
    out + rest
}

#[test] // H§14 #36, first sentence
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_36_member_session_shows_the_phase_after_the_logo() {
    let fx = Fx::new();
    fx.view(Some(ID));
    fx.state(ID, DRAINING);
    let d = hud(&fx);
    assert_eq!(d.phase.as_deref(), Some("draining"));

    let compact = ansi(&d, 200);
    assert_eq!(strip(&compact).find(&format!("▌▌▌ {LOGO} {TMUX} draining {BRANCH} main")), Some(0), "{compact:?}");
    assert!(compact.starts_with(&format!("{STRIPE}\x1b[1;97m{LOGO}\x1b[0m \x1b[31m{TMUX} draining\x1b[0m \x1b[1;34m{BRANCH} main")), "{compact:?}");

    // At every `COLUMNS`.
    for width in [200, 115, 100, 80, 60, 40, 30, 20] {
        let compact = ansi(&d, width);
        assert!(strip(&compact).starts_with(&format!("▌▌▌ {LOGO} {TMUX} draining")), "{width}: {compact:?}");
        assert!(compact.contains(&format!("{LOGO}\x1b[0m \x1b[31m{TMUX} draining")), "{width}: {compact:?}");
    }
}

#[test] // H§14 #36, from the second sentence
#[ignore = "timing: collect waits only 200 ms for the stdin that sets the asserted cwd and effort"]
fn h14_36_phase_colors_and_hidden_cases() {
    let fx = Fx::new();
    fx.view(Some(ID));
    let state = |phase: &str| fx.state(ID, format!(r#"{{"version":1,"phase":"{phase}"}}"#).as_bytes());

    // `building`, `stopping`, `down` → SGR `33`, `1;31`, `2`.
    for (phase, sgr) in [("building", "33"), ("stopping", "1;31"), ("down", "2")] {
        state(phase);
        let d = hud(&fx);
        assert_eq!(d.phase.as_deref(), Some(phase));
        let compact = ansi(&d, 200);
        assert!(compact.contains(&format!("{LOGO}\x1b[0m \x1b[{sgr}m{TMUX} {phase}")), "{compact:?}");
    }

    // The render of a non-member session: the reference for each hidden case.
    fx.view(None);
    state("draining");
    let none = hud(&fx);
    assert_eq!(none.phase, None);
    let reference = ansi(&none, 200);
    assert!(strip(&reference).starts_with(&format!("▌▌▌ {LOGO} {BRANCH} main")), "{reference:?}");
    assert!(!reference.contains(TMUX));
    let hidden = |label: &str| {
        let d = hud(&fx);
        assert_eq!(ansi(&d, 200), reference, "{label}");
        d.phase
    };

    // `up` and `other`: the value is read, and no segment shows.
    fx.view(Some(ID));
    for phase in ["up", "other"] {
        state(phase);
        assert_eq!(hidden(phase).as_deref(), Some(phase));
    }
    // `version = 2`.
    fx.state(ID, br#"{"version":2,"phase":"draining"}"#);
    assert_eq!(hidden("version 2"), None);
    // Bad JSON.
    fx.state(ID, b"not json");
    assert_eq!(hidden("bad JSON"), None);
    // A missing file.
    std::fs::remove_file(fx.paths().workspaces_dir().join(ID).join("workspace.json")).unwrap();
    assert_eq!(hidden("missing file"), None);
    // A marker `ws_id` of `../x` or `ABC`: the file that a join with no check reads is there, and is not read.
    for id in ["../x", "ABC"] {
        fx.state(id, DRAINING);
        fx.view(Some(id));
        assert_eq!(hidden(id), None);
    }
}

// ---- the start-time rule (session run time design T§2.2, T§7 item 2) ----

/// A ULID whose time is 1_800_000_000_000 ms: the session's own start is 1_800_000_000.
const SID: &str = "01MCC5RM000000000000000000";
const OWN: u64 = 1_800_000_000;
/// Another zygo session.
const OTHER: &str = "01MCC5RMZ70000000000000001";
const PANE: &str = "kabcd2345";

/// A member view of `ws_id`, pane `PANE`, zygo session `session` (in memory; `member_read` reads no `view.json`).
fn member(session: &str, ws_id: &str) -> SessionView {
    let member = Member { ws_id: ws_id.into(), pane: PANE.into(), ..Default::default() };
    SessionView { session: session.into(), workspace: Some(ViewWorkspace { member, resume_note: None, ..Default::default() }), ..Default::default() }
}

/// A version-1 `workspace.json` in phase `up` whose `members` is `{PANE: record}`.
fn with_record(record: serde_json::Value) -> Vec<u8> {
    serde_json::json!({ "version": 1, "phase": "up", "members": { PANE: record } }).to_string().into_bytes()
}

/// The start for `record` in a member view of session `SID`.
fn start_of(record: serde_json::Value) -> Option<u64> {
    let fx = Fx::new();
    fx.state(ID, &with_record(record));
    start(&fx.paths(), &member(SID, ID))
}

#[test] // rule 4: `first_started_at` when the record names this session, before `pending`
fn start_rule_first_started_at_when_the_record_names_this_session() {
    let fx = Fx::new();
    fx.state(ID, &with_record(serde_json::json!({ "zygo_session": SID, "first_started_at": 1_700_000_000u64 })));
    assert_eq!(member_read(&fx.paths(), &member(SID, ID)), MemberRead { phase: Some("up".into()), start: Some(1_700_000_000), peers: false });
    let p = serde_json::json!({ "zygo_session": SID, "started_at": 1_750_000_000u64 });
    assert_eq!(start_of(serde_json::json!({ "zygo_session": SID, "pending": p, "first_started_at": 1_700_000_000u64 })), Some(1_700_000_000));
    // The record belongs through `pending` only (`record_of`, `crates/zygo-hooks/src/workspace.rs:480-482`).
    assert_eq!(start_of(serde_json::json!({ "zygo_session": OTHER, "pending": p, "first_started_at": 1_700_000_000u64 })), Some(1_700_000_000));
}

#[test] // rule 5: `pending.started_at` when the field is absent and `pending` names this session
fn start_rule_pending_when_the_field_is_absent() {
    let p = serde_json::json!({ "zygo_session": SID, "started_at": 1_750_000_000u64 });
    assert_eq!(start_of(serde_json::json!({ "pending": p })), Some(1_750_000_000));
    assert_eq!(start_of(serde_json::json!({ "zygo_session": OTHER, "pending": p })), Some(1_750_000_000));
}

#[test] // rules 3 and 6: the session's own start
fn start_rule_own_start_for_another_session_no_record_and_an_old_record() {
    // A record of another session (graph row 61): neither `zygo_session` nor `pending.zygo_session` is `SID`.
    let p = serde_json::json!({ "zygo_session": OTHER, "started_at": 1_750_000_000u64 });
    assert_eq!(start_of(serde_json::json!({ "zygo_session": OTHER, "pending": p, "first_started_at": 1_700_000_000u64 })), Some(OWN));
    // No record: `members` without the pane, and no `members` key.
    let fx = Fx::new();
    fx.state(ID, br#"{"version":1,"phase":"up","members":{}}"#);
    assert_eq!(start(&fx.paths(), &member(SID, ID)), Some(OWN));
    fx.state(ID, br#"{"version":1,"phase":"up"}"#);
    assert_eq!(start(&fx.paths(), &member(SID, ID)), Some(OWN));
    // A committed old record: no field, no `pending` (T§4).
    assert_eq!(start_of(serde_json::json!({ "zygo_session": SID })), Some(OWN));
}

#[test] // T§2.2: a value of 0 counts as unknown
fn start_rule_zero_counts_as_absent() {
    let p = serde_json::json!({ "zygo_session": SID, "started_at": 1_750_000_000u64 });
    assert_eq!(start_of(serde_json::json!({ "zygo_session": SID, "pending": p, "first_started_at": 0 })), Some(1_750_000_000));
    assert_eq!(start_of(serde_json::json!({ "zygo_session": SID, "first_started_at": 0 })), Some(OWN));
    let p0 = serde_json::json!({ "zygo_session": SID, "started_at": 0 });
    assert_eq!(start_of(serde_json::json!({ "pending": p0 })), Some(OWN));
    // An own start of 0 is none.
    let fx = Fx::new();
    assert_eq!(start(&fx.paths(), &SessionView { session: "00000000000000000000000000".into(), ..Default::default() }), None);
}

#[test] // rule 2 (graph row 62): any read failure gives no start, and no ULID fallback
fn start_rule_no_start_when_workspace_json_fails_a_read_check() {
    let rec = serde_json::json!({ "zygo_session": SID, "first_started_at": 1_700_000_000u64 });
    let fx = Fx::new();
    // A bad `ws_id`: no path is built, so no file is read.
    fx.state(ID, &with_record(rec.clone()));
    assert_eq!(member_read(&fx.paths(), &member(SID, "../x")), MemberRead::default());
    // A missing file.
    let fx = Fx::new();
    assert_eq!(member_read(&fx.paths(), &member(SID, ID)), MemberRead::default());
    // A file above 64 KiB, a parse error, `version` 2.
    for body in [
        padded(64 * 1024 + 1),
        b"not json".to_vec(),
        serde_json::json!({ "version": 2, "phase": "up", "members": { PANE: rec } }).to_string().into_bytes(),
    ] {
        fx.state(ID, &body);
        assert_eq!(member_read(&fx.paths(), &member(SID, ID)), MemberRead::default());
    }
    // The pane's record does not decode: no start; the phase still shows.
    for bad in [serde_json::json!({ "zygo_session": SID, "first_started_at": "x" }), serde_json::json!(7)] {
        fx.state(ID, &with_record(bad));
        assert_eq!(member_read(&fx.paths(), &member(SID, ID)), MemberRead { phase: Some("up".into()), start: None, peers: false });
    }
    // `members` is not an object: no start; the phase still shows.
    fx.state(ID, br#"{"version":1,"phase":"up","members":[]}"#);
    assert_eq!(member_read(&fx.paths(), &member(SID, ID)), MemberRead { phase: Some("up".into()), start: None, peers: false });
}

#[test] // rule 1: outside a workspace, the ULID time of `view.session`; no file read
fn start_rule_outside_a_workspace() {
    let fx = Fx::new();
    let own = |s: &str| member_read(&fx.paths(), &SessionView { session: s.into(), ..Default::default() });
    assert_eq!(own(SID), MemberRead { phase: None, start: Some(OWN), peers: false });
    for bad in ["S1", "", "80000000000000000000000000"] {
        assert_eq!(own(bad), MemberRead::default(), "{bad:?}");
    }
    assert!(!fx.paths().workspaces_dir().exists());
}

#[test] // rule 5 needs `pending.zygo_session == session`: a `pending` of another session gives the own start (rule 6)
fn start_rule_pending_of_another_session_gives_the_own_start() {
    let p = serde_json::json!({ "zygo_session": OTHER, "started_at": 1_750_000_000u64 });
    assert_eq!(start_of(serde_json::json!({ "zygo_session": SID, "pending": p })), Some(OWN));
}

#[test] // T§2.6, H§7.6 as amended (graph row 65): `collect` takes the phase and the start from one `member_read` of
        // the `view.json` of its session dir. `ZYGO_SESSION_DIR` is not set here: the old `phase::read` call would give no phase.
fn collect_run_time_and_phase_come_from_one_member_read() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    let at = |now: u64| {
        let env = move |key: &str| (key == "ZYGO_TEST_NOW").then(|| OsString::from(now.to_string()));
        let d = collect(Box::new(Cursor::new(Vec::new())), &fx.dir, &fx.paths(), &env, Instant::now() + Duration::from_secs(10), &|_, _| false);
        (d.phase, d.run_time)
    };
    // A member whose record names this session: `first_started_at`.
    member(SID, ID).save(&sd).unwrap();
    fx.state(ID, &with_record(serde_json::json!({ "zygo_session": SID, "first_started_at": 1_700_000_000u64 })));
    assert_eq!(at(1_700_000_000 + 18_720), (Some("up".into()), Some(18_720)));
    // Start > now: 0 (T§2.3).
    assert_eq!(at(1_699_999_999), (Some("up".into()), Some(0)));
    // `members` does not parse: the phase stays, no run time (RT-2 review fix).
    fx.state(ID, br#"{"version":1,"phase":"up","members":7}"#);
    assert_eq!(at(1_700_000_000), (Some("up".into()), None));
    // A failed read check (`version` 2): neither, and no ULID fallback (T§2.2 rule 2).
    fx.state(ID, br#"{"version":2,"phase":"up"}"#);
    assert_eq!(at(OWN + 18_720), (None, None));
    // Outside a workspace: the ULID time of `view.session` (rule 1); a session that is not a ULID: none.
    SessionView { session: SID.into(), ..Default::default() }.save(&sd).unwrap();
    assert_eq!(at(OWN + 18_720), (None, Some(18_720)));
    SessionView { session: "S1".into(), ..Default::default() }.save(&sd).unwrap();
    assert_eq!(at(OWN + 18_720), (None, None));
}

/// `read` (H§7.6, AU25) reads only `version` and `phase`: a `members` value that the start rule cannot parse does not
/// change the phase.
#[test]
fn read_keeps_the_phase_when_members_does_not_parse() {
    let fx = Fx::new();
    fx.view(Some(ID));
    // A duplicate `members` key.
    let dup = br#"{"version":1,"phase":"draining","members":{},"members":{}}"#.to_vec();
    // `members` nested 129 levels deep (serde_json's recursion limit is 128).
    let deep = format!(r#"{{"version":1,"phase":"draining","members":{}{}}}"#, "[".repeat(129), "]".repeat(129)).into_bytes();
    // Bytes that are not UTF-8 in a string under `members`.
    let mut bad_utf8 = br#"{"version":1,"phase":"draining","members":{"kabcd2345":{"zygo_session":""#.to_vec();
    bad_utf8.extend_from_slice(&[0xff, 0xfe]);
    bad_utf8.extend_from_slice(br#""}}}"#);
    for (name, body) in [("duplicate", dup), ("deep", deep), ("not utf-8", bad_utf8)] {
        fx.state(ID, &body);
        assert_eq!(fx.read(), Some("draining".into()), "{name}");
    }
}

#[test] // automatic enlistment E§5.8 row "HUD": no phase segment for a direct member; the name and the mail show
fn enlist_hud_hides_the_phase_and_shows_name_and_mail_for_a_direct_member() {
    let fx = Fx::new();
    let sd = SessionDir::new(fx.dir.clone());
    fx.state(
        ID,
        &serde_json::json!({ "version": 1, "phase": "draining", "members": { PANE: { "zygo_session": SID, "first_started_at": 1_700_000_000u64 }, "kzzzz2222": {} } })
            .to_string()
            .into_bytes(),
    );
    let new = fx.paths().workspaces_dir().join(ID).join("mail").join(PANE).join("new");
    std::fs::create_dir_all(&new).unwrap();
    std::fs::write(new.join(format!("{OTHER}.json")), "{}").unwrap();
    let view = |direct: bool| {
        let member = Member { ws_id: ID.into(), pane: PANE.into(), name: Some("wt-en".into()), direct, ..Default::default() };
        SessionView { session: SID.into(), workspace: Some(ViewWorkspace { member, ..Default::default() }), ..Default::default() }
    };
    let env = |key: &str| (key == "ZYGO_TEST_NOW").then(|| OsString::from("1700000100"));
    let hud_of = |v: &SessionView| {
        v.save(&sd).unwrap();
        collect(Box::new(Cursor::new(Vec::new())), &fx.dir, &fx.paths(), &env, Instant::now() + Duration::from_secs(10), &|_, _| false)
    };

    let direct = view(true);
    assert_eq!(member_read(&fx.paths(), &direct), MemberRead { phase: None, start: Some(1_700_000_000), peers: true });
    let d = hud_of(&direct);
    assert_eq!(fx.read(), None);
    assert_eq!((d.phase.as_deref(), d.member_name.as_deref(), d.unread), (None, Some("wt-en"), Some(1)));
    let line = strip(&ansi(&d, 200));
    assert!(!line.contains(TMUX) && line.contains("wt-en"), "{line}");
    // The mail segment shows: the line with no unread count is another line.
    assert_ne!(line, strip(&ansi(&HudData { unread: None, ..d.clone() }, 200)), "{line}");

    // Control: the same member on a pane shows the phase.
    let pane = view(false);
    assert_eq!(member_read(&fx.paths(), &pane), MemberRead { phase: Some("draining".into()), start: Some(1_700_000_000), peers: true });
    let d = hud_of(&pane);
    assert_eq!(fx.read().as_deref(), Some("draining"));
    assert_eq!((d.phase.as_deref(), d.member_name.as_deref(), d.unread), (Some("draining"), Some("wt-en"), Some(1)));
    let line = strip(&ansi(&d, 200));
    assert!(line.contains(&format!("{TMUX} draining")) && line.contains("wt-en"), "{line}");
}

#[test] // operator request 2026-12-03: `peers` is true when `members` holds a key other than the session's pane
fn member_read_peers_counts_the_other_members() {
    let fx = Fx::new();
    let peers = |members: serde_json::Value| {
        fx.state(ID, serde_json::json!({ "version": 1, "phase": "up", "members": members }).to_string().as_bytes());
        member_read(&fx.paths(), &member(SID, ID)).peers
    };
    assert!(!peers(serde_json::json!({})));
    assert!(!peers(serde_json::json!({ PANE: {} })));
    assert!(peers(serde_json::json!({ PANE: {}, "kzzzz2222": {} })));
    assert!(peers(serde_json::json!({ "kzzzz2222": {} })));
    // The pane's record does not decode: the other member still counts.
    assert!(peers(serde_json::json!({ PANE: 7, "kzzzz2222": {} })));
    assert!(!peers(serde_json::json!([])));
    fx.state(ID, br#"{"version":1,"phase":"up"}"#);
    assert!(!member_read(&fx.paths(), &member(SID, ID)).peers);
}
