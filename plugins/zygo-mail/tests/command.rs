#![cfg(unix)]
//! The command line `zygo mail` in the plugin (PH-21, D5): `zygo mail watch` with its sync start before each look (mail
//! sync design S§8.1 row 3, S§8.4; M§8, M§13 #7), the workspace lookup, `send` bodies and the confirmation of a
//! launch-made state for `sync` (E AU13). A fake shell gives the time, the working folder and the environment, so no
//! test waits: each poll moves a virtual clock. The start of the sync child is the recorded start of the test host.
mod common;

use std::cell::Cell;
use std::collections::HashMap;
use std::fs;
use std::io::{sink, Cursor};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use common::{host, Machine, Remote, ALICE, WS_ID};
use zygo_mail::command::{run, Cli, WATCH_POLL};
use zygo_mail::store::{self, Message};
use zygo_mail::sync::state::{read_last_start, write_last_start};
use zygo_mail::verb::{Output, Term};
use zygo_mail::{Held, Host, Member};

/// Every test takes this lock: the sync host of a thread is shared with the other tests of the target.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// The plugin host of the call: the commands under test use only the lock and the clock.
struct Calls;

/// The random bits of the ids: one more for each call, so no two sends of a test share an id.
static RANDOM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Host for Calls {
    fn now_ms(&self) -> u64 {
        1_700_000_000_000
    }
    fn random80(&self) -> u128 {
        u128::from(RANDOM.fetch_add(1, std::sync::atomic::Ordering::SeqCst))
    }
    fn lock(&self, path: &str, exclusive: bool, _: u32) -> Result<Option<Held>, String> {
        // The state lock of `sync`'s confirmation: the file in the workspace folder, taken as the host does.
        let _ = exclusive;
        if path.ends_with("/lock") {
            Ok(Some(Box::new(())))
        } else {
            Err("no other lock in these tests".into())
        }
    }
    fn max_unread(&self) -> u32 {
        500
    }
    fn wake(&self, _: &str, _: &[String]) {}
    fn wake_own(
        &self,
        _: &zygo_mail::store::Paths<'_>,
        _: &zygo_mail::store::Workspace,
        _: &str,
        _: zygo_mail::wake::Own,
        _: Option<u32>,
    ) -> zygo_mail::wake::Outcome {
        zygo_mail::wake::Outcome::NotLive
    }
    fn member(&self) -> Option<Member> {
        None
    }
}

/// A shell of virtual time: each `now` moves 1 s, `sleep` moves nothing and counts.
struct Shell {
    env: HashMap<&'static str, String>,
    ticks: Cell<u64>,
    sleeps: Cell<u64>,
}

impl Shell {
    fn new(env: &[(&'static str, &str)]) -> Shell {
        Shell { env: env.iter().map(|(k, v)| (*k, v.to_string())).collect(), ticks: Cell::new(0), sleeps: Cell::new(0) }
    }
}

impl Cli for Shell {
    fn env(&self, name: &str) -> Option<String> {
        self.env.get(name).cloned()
    }
    fn cwd(&self) -> String {
        "/".into()
    }
    fn read_arg_file(&self, path: &str, _: u64) -> Result<Vec<u8>, String> {
        fs::read(path).map_err(|e| e.to_string())
    }
    fn now(&self) -> Duration {
        let n = self.ticks.get();
        self.ticks.set(n + 1);
        Duration::from_secs(n)
    }
    fn sleep(&self, d: Duration) {
        assert_eq!(d, WATCH_POLL);
        self.sleeps.set(self.sleeps.get() + 1);
    }
}

fn cmd(m: &Machine, sh: &Shell, args: &[&str]) -> Output {
    cmd_in(m, sh, args, b"")
}

fn cmd_in(m: &Machine, sh: &Shell, args: &[&str], input: &[u8]) -> Output {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut input, mut ask) = (Cursor::new(input.to_vec()), sink());
    let mut term = Term { input: &mut input, ask: &mut ask };
    run(&Calls, sh, &m.paths.workspaces, &m.paths.cache, &args, &mut term)
}

/// Sync on for `app` with host `a`, and the member `alice`.
fn machine() -> (Remote, Machine) {
    let r = Remote::new();
    let m = Machine::new(&r);
    m.config(Some("a"), "");
    m.workspace(&[(ALICE, "alice")]);
    (r, m)
}

fn spawned() -> usize {
    host().spawned.borrow().len()
}

/// One message in `new/` of `ALICE`; its file id is the ULID `id`.
fn put(m: &Machine, id: &str, subject: &str) {
    let msg = Message {
        version: 1,
        id: id.into(),
        from: "cli".into(),
        to: "alice".into(),
        sent_at: "2023-11-14T22:13:20Z".into(),
        subject: subject.into(),
        body: "b".into(),
        extra: Default::default(),
    };
    store::deliver(&m.paths.workspaces.join(WS_ID).join("mail"), ALICE, "alice", &msg, 500).unwrap();
}

const ENV: &[(&str, &str)] = &[("ZYGO_WORKSPACE", WS_ID)];

#[test] // M§8; S§8.1 row 3: the step runs before each look; the rate limit holds the next starts
fn watch_starts_the_sync_child_once_under_the_gap_and_looks_until_the_timeout() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    let sh = Shell::new(ENV);
    let o = cmd(&m, &sh, &["watch", "alice", "--timeout", "5s"]);
    assert_eq!(o, Output { stdout: String::new(), stderr: String::new(), code: 1 });
    // One start at the first look; `last_start` is written for the hooks and the other watches; the gap (60 s) holds the rest.
    assert_eq!(spawned(), 1);
    assert!(read_last_start(&m.sp()).is_some());
    // The clock reads 0 s at the start and 1 s after each look: the timeout (5 s) is reached at the fifth look, so four
    // polls sleep.
    assert_eq!(sh.sleeps.get(), 4);
}

#[test] // M§8 (A4): the count comes before the clock; the mail already there is returned with a zero timeout
fn watch_prints_one_line_per_new_message_and_keeps_them_in_new() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    put(&m, "01J0000000000000000000000A", "s1");
    put(&m, "01J0000000000000000000000B", "a\u{1b}b");
    let sh = Shell::new(ENV);
    let o = cmd(&m, &sh, &["watch", "alice", "--timeout", "0s"]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(o.stdout, "01J0000000000000000000000A cli s1\n01J0000000000000000000000B cli a\\u{1b}b\n");
    assert_eq!(store::unread(&m.paths.workspaces.join(WS_ID).join("mail"), ALICE).unwrap(), 2);
    assert_eq!(sh.sleeps.get(), 0);
    // The step ran before that look.
    assert_eq!(spawned(), 1);
}

#[test] // S§8.1 row 3: a start that a hook made is the start of the watch
fn watch_holds_a_start_that_a_hook_made() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    write_last_start(&m.sp(), now).unwrap();
    let o = cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "3s"]);
    assert_eq!(o.code, 1);
    assert_eq!(spawned(), 0);
    assert_eq!(read_last_start(&m.sp()), Some(now));
}

#[test] // S§8.1 row 3: sync off, or a config that does not load, starts no child
fn watch_with_sync_off_or_a_bad_config_starts_no_child() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    for text in ["", "[mail]\nhost = \"a\"\n", "[mail.workspace.app]\nsync = \"zygo/mail\"\n"] {
        fs::write(&m.config_file, text).unwrap();
        let o = cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "2s"]);
        assert_eq!(o.code, 1, "{text:?}");
    }
    *host().mail.borrow_mut() = Some(Err("bad".into()));
    assert_eq!(cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "2s"]).code, 1);
    *host().mail.borrow_mut() = None;
    assert_eq!(spawned(), 0);
    assert_eq!(read_last_start(&m.sp()), None);
    assert!(m.errors().is_empty());
}

#[test] // S§8.1 row 3, S-C1: a child that does not start gives one errors.log line per start, with the origin `watch`
fn watch_child_that_does_not_start_writes_one_errors_log_line() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    *host().spawn_fails.borrow_mut() = Some("no program".into());
    let o = cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "3s"]);
    *host().spawn_fails.borrow_mut() = None;
    assert_eq!(o.code, 1);
    let log = m.errors();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("watch: cannot start the mail sync child: "), "{log}");
}

#[test] // M§8: the member is this pane's (`ZYGO_PANE`) or a name; neither is a usage error (A2, A3)
fn watch_names_a_member_or_takes_this_pane() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    put(&m, "01J0000000000000000000000A", "s1");
    let line = "01J0000000000000000000000A cli s1\n";
    let by_name = cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "0s"]);
    let by_key = cmd(&m, &Shell::new(ENV), &["watch", ALICE, "--timeout", "0s"]);
    let by_pane = cmd(&m, &Shell::new(&[("ZYGO_WORKSPACE", WS_ID), ("ZYGO_PANE", ALICE)]), &["watch", "--timeout", "0s"]);
    for o in [by_name, by_key, by_pane] {
        assert_eq!((o.code, o.stdout.as_str()), (0, line), "{}", o.stderr);
    }
    let o = cmd(&m, &Shell::new(ENV), &["watch", "--timeout", "0s"]);
    assert_eq!((o.code, o.stderr.as_str()), (2, "zygo mail watch: no member for this pane; pass a name\n"));
    let o = cmd(&m, &Shell::new(ENV), &["watch", "alice", "--timeout", "soon"]);
    assert_eq!((o.code, o.stderr.as_str()), (2, "zygo: bad --timeout value soon: use <n>s, <n>m, <n>h or <n>d\n"));
    let o = cmd(&m, &Shell::new(ENV), &["watch", "nobody", "--timeout", "0s"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "zygo: unknown target; known names: alice\n"));
}

#[test] // FX-28: the workspace lookup by `ZYGO_WORKSPACE`: a bad id, an id with no state
fn the_workspace_by_env_has_its_error_lines() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let o = cmd(&m, &Shell::new(&[("ZYGO_WORKSPACE", "../x")]), &["ls"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "invalid workspace id ../x\n"));
    let o = cmd(&m, &Shell::new(&[("ZYGO_WORKSPACE", "fedcba9876543210")]), &["ls"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "zygo: no workspace with id fedcba9876543210\n"));
    // A state folder that is a link reads as none.
    let moved = m.dir.path().join("elsewhere");
    fs::rename(m.paths.workspaces.join(WS_ID), &moved).unwrap();
    std::os::unix::fs::symlink(&moved, m.paths.workspaces.join(WS_ID)).unwrap();
    let o = cmd(&m, &Shell::new(ENV), &["ls"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, format!("zygo: no workspace with id {WS_ID}\n").as_str()));
}

#[test] // D5: `send` takes the body from `-` (stdin) or `--file`; over 1 MiB it is refused; both is a usage error
fn send_reads_its_body_from_stdin_or_a_file() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let sh = Shell::new(&[("ZYGO_WORKSPACE", WS_ID), ("ZYGO_PANE", ALICE)]);
    let o = cmd_in(&m, &sh, &["send", "alice", "--subject", "hi", "-"], b"from stdin");
    assert_eq!(o.code, 0, "{}", o.stderr);
    let f = m.dir.path().join("body.txt");
    fs::write(&f, "from a file").unwrap();
    let o = cmd(&m, &sh, &["send", "alice", "--subject", "hi", "--file", f.to_str().unwrap()]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    let mail = m.paths.workspaces.join(WS_ID).join("mail");
    let msgs = store::read_held(&mail, ALICE, 10, 0).unwrap();
    let bodies: Vec<&str> = msgs.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, ["from stdin", "from a file"]);
    let big = vec![b'x'; store::BODY_MAX + 1];
    let o = cmd_in(&m, &sh, &["send", "alice", "-"], &big);
    assert_eq!((o.code, o.stderr.as_str()), (1, "zygo: body is larger than 1 MiB\n"));
    let o = cmd(&m, &sh, &["send", "alice", "--file", "/no/such/file"]);
    assert_eq!(o.code, 1);
    assert!(o.stderr.starts_with("zygo mail send: cannot read /no/such/file: "), "{}", o.stderr);
}

#[test] // E AU13: `zygo mail sync` by a person (no `ZYGO_SESSION`) confirms a launch-made state; an agent's call does not
fn sync_confirms_a_launch_made_state_for_a_person_only() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    m.edit_workspace(|v| v["auto_enlisted"] = serde_json::json!(true));
    let state =
        || -> serde_json::Value { serde_json::from_slice(&fs::read(m.paths.workspaces.join(WS_ID).join("workspace.json")).unwrap()).unwrap() };
    let agent = Shell::new(&[("ZYGO_WORKSPACE", WS_ID), ("ZYGO_SESSION", "01JTESTSESSIONAAAAAAAAAAAA")]);
    let o = cmd(&m, &agent, &["sync"]);
    assert_eq!(o.code, 1);
    assert_eq!(state()["auto_enlisted"], serde_json::json!(true));
    let before = state();
    let person = Shell::new(ENV);
    // The sync itself needs a remote that this test does not have; the confirmation comes first.
    let _ = cmd(&m, &person, &["sync"]);
    let after = state();
    assert!(after.get("auto_enlisted").is_none(), "{after}");
    // Every other key and the key order stay.
    let keys = |v: &serde_json::Value| v.as_object().unwrap().keys().filter(|k| *k != "auto_enlisted").cloned().collect::<Vec<_>>();
    assert_eq!(keys(&before), keys(&after));
}

#[test] // D6: `--name` picks the workspace by name: none, one, or a shared name
fn sync_name_option_picks_the_workspace_by_name() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let sh = Shell::new(&[]);
    let o = cmd(&m, &sh, &["sync", "--name", "nope"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "zygo: no workspace named nope\n"));
    // A second state folder with the same name: the shared-name line.
    let other = m.paths.workspaces.join("fedcba9876543210");
    fs::create_dir_all(&other).unwrap();
    let ws = fs::read(m.paths.workspaces.join(WS_ID).join("workspace.json")).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&ws).unwrap();
    v["id"] = serde_json::json!("fedcba9876543210");
    fs::write(other.join("workspace.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    let o = cmd(&m, &sh, &["sync", "--name", "app"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "zygo: more than one workspace has the name app; run in its checkout\n"));
}

#[test] // AU44, D7: the hidden child form is silent, also for a bad id
fn the_background_child_is_silent_for_a_bad_id() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    for id in ["../x", "fedcba9876543210"] {
        let o = cmd(&m, &Shell::new(&[]), &["sync", "--ws-id", id, "--background"]);
        assert_eq!(o, Output::default(), "{id}");
    }
}

#[test] // D20: the hidden `wake-own` gives one outcome word on one line; a bad id, key or try is a usage error
fn wake_own_gives_one_word_and_refuses_a_bad_argument() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    for own in ["1", "4", "queue"] {
        let o = cmd(&m, &Shell::new(&[]), &["wake-own", WS_ID, ALICE, own]);
        assert_eq!(o, Output { stdout: "not-live\n".into(), ..Default::default() }, "{own}");
        let o = cmd(&m, &Shell::new(&[]), &["wake-own", WS_ID, ALICE, own, "--budget-ms", "3500"]);
        assert_eq!(o, Output { stdout: "not-live\n".into(), ..Default::default() }, "{own} with a budget");
    }
    for args in [
        &["wake-own", WS_ID, ALICE, "0"][..],
        &["wake-own", WS_ID, ALICE, "5"],
        &["wake-own", WS_ID, ALICE],
        &["wake-own", WS_ID, "../x", "1"],
        &["wake-own", "../x", ALICE, "1"],
        &["wake-own", WS_ID, ALICE, "1", "extra"],
        &["wake-own", WS_ID, ALICE, "1", "--budget-ms"],
        &["wake-own", WS_ID, ALICE, "1", "--budget-ms", "x"],
        &["wake-own", WS_ID, ALICE, "1", "--budget-ms", "-5"],
        &["wake-own", WS_ID, ALICE, "1", "--budget-ms", "9", "extra"],
    ] {
        assert_eq!(cmd(&m, &Shell::new(&[]), args).code, 2, "{args:?}");
    }
}
