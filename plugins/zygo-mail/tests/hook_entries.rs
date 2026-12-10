#![cfg(unix)]
//! The two entries of the verb `mail` that the core calls for the hooks and for `zygo mail watch` (mail sync design
//! S§8.1 rows 2 and 3, S§8.4, S§10.4): `remote <id>`, the remote addresses of the session text, and `start <id>
//! <origin>`, the start of the sync child by the gap. The sync gate and the gap are decided here and nowhere else.
mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{empty, sink};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use common::{host, Machine, Remote, WS_ID};
use zygo_mail::store::{Paths, Workspace};
use zygo_mail::sync::registry::{write_cache, MemberCache};
use zygo_mail::sync::state::{read_last_start, write_last_start};
use zygo_mail::verb::{run, Output, Term};
use zygo_mail::wake::{Outcome, Own};
use zygo_mail::{Held, Host, Member};

/// Every test takes this lock: the sync host of a thread is shared with the other tests of the target.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// The plugin host of the verb call: the two entries use none of its calls.
struct NoCalls;

impl Host for NoCalls {
    fn now_ms(&self) -> u64 {
        0
    }
    fn random80(&self) -> u128 {
        0
    }
    fn lock(&self, _: &str, _: bool, _: u32) -> Result<Option<Held>, String> {
        Err("no lock in these tests".into())
    }
    fn max_unread(&self) -> u32 {
        500
    }
    fn wake(&self, _: &str, _: &[String]) {}
    fn wake_own(&self, _: &Paths<'_>, _: &Workspace, _: &str, _: Own, _: Option<u32>) -> Outcome {
        panic!("the entry under test must not wake")
    }
    fn member(&self) -> Option<Member> {
        None
    }
}

/// The host of the entry `wake-own`: it records each call and answers with `answer`.
struct Own1 {
    answer: Outcome,
    calls: RefCell<Vec<(String, Own)>>,
    budgets: RefCell<Vec<Option<u32>>>,
}

impl Host for Own1 {
    fn now_ms(&self) -> u64 {
        0
    }
    fn random80(&self) -> u128 {
        0
    }
    fn lock(&self, _: &str, _: bool, _: u32) -> Result<Option<Held>, String> {
        Err("no lock in these tests".into())
    }
    fn max_unread(&self) -> u32 {
        500
    }
    fn wake(&self, _: &str, _: &[String]) {}
    fn wake_own(&self, _: &Paths<'_>, _: &Workspace, key: &str, own: Own, budget_ms: Option<u32>) -> Outcome {
        self.calls.borrow_mut().push((key.to_string(), own));
        self.budgets.borrow_mut().push(budget_ms);
        self.answer.clone()
    }
    fn member(&self) -> Option<Member> {
        None
    }
}

fn call(m: &Machine, args: &[&str]) -> Output {
    call_with(&NoCalls, m, args)
}

fn call_with(host: &dyn Host, m: &Machine, args: &[&str]) -> Output {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let (mut input, mut ask) = (empty(), sink());
    let mut term = Term { input: &mut input, ask: &mut ask };
    run(host, &m.paths.workspaces, &m.paths.cache, "mail", &args, &mut term)
}

fn remote(m: &Machine) -> Output {
    call(m, &["remote", WS_ID])
}

fn start(m: &Machine, origin: &str) -> Output {
    call(m, &["start", WS_ID, origin])
}

/// Sync on for `app` with host `a`, one member, and a member cache of `bob`, `dan` on `b` and `carol` on `c`.
fn machine() -> (Remote, Machine) {
    let r = Remote::new();
    let m = Machine::new(&r);
    m.config(Some("a"), "");
    m.workspace(&[(common::ALICE, "alice")]);
    let hosts = BTreeMap::from([("b".to_string(), vec!["bob".to_string(), "dan".to_string()]), ("c".to_string(), vec!["carol".to_string()])]);
    write_cache(&m.sp(), &MemberCache { hosts }).unwrap();
    (r, m)
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn spawned() -> usize {
    host().spawned.borrow().len()
}

#[test]
fn remote_lists_each_address_once_in_host_order_with_sync_on() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    assert_eq!(remote(&m), Output { stdout: "bob@b\ndan@b\ncarol@c\n".into(), stderr: String::new(), code: 0 });
}

#[test]
fn remote_is_empty_with_sync_off_unconfirmed_or_no_config() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    // Sync not set for the workspace.
    fs::write(&m.config_file, "[mail]\nhost = \"a\"\n").unwrap();
    assert_eq!(remote(&m).stdout, "");
    // Sync set, no host.
    fs::write(&m.config_file, "[mail.workspace.app]\nsync = \"zygo/mail\"\n").unwrap();
    assert_eq!(remote(&m).stdout, "");
    // Sync on, but a launch made the state and no person confirmed it (E AU13).
    m.config(Some("a"), "");
    assert_eq!(remote(&m).stdout, "bob@b\ndan@b\ncarol@c\n");
    m.edit_workspace(|v| v["auto_enlisted"] = serde_json::json!(true));
    assert_eq!(remote(&m).stdout, "");
    // A config that does not load.
    m.edit_workspace(|v| v["auto_enlisted"] = serde_json::json!(false));
    fs::write(&m.config_file, "[mail\n").unwrap();
    *host().mail.borrow_mut() = Some(Err("bad".into()));
    assert_eq!(remote(&m).stdout, "");
    *host().mail.borrow_mut() = None;
}

#[test]
fn remote_without_the_cache_or_the_workspace() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    fs::remove_file(&m.sp().members).unwrap();
    assert_eq!(remote(&m), Output::default());
    let o = call(&m, &["remote", "fedcba9876543210"]);
    assert_eq!((o.code, o.stdout.as_str()), (1, ""));
    assert_eq!(o.stderr, "zygo: no workspace with id fedcba9876543210");
}

#[test]
fn start_spawns_one_child_then_holds_the_gap() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    assert_eq!(start(&m, "hook"), Output::default());
    assert_eq!(*host().spawned.borrow(), [WS_ID.to_string()]);
    let at = read_last_start(&m.sp()).expect("last_start written before the spawn");
    assert!(at.abs_diff(unix_now()) <= 5, "{at}");
    // Inside the gap (60 s): no second child, `last_start` as it was.
    assert_eq!(start(&m, "hook"), Output::default());
    assert_eq!(spawned(), 1);
    assert_eq!(read_last_start(&m.sp()), Some(at));
    // After the gap.
    write_last_start(&m.sp(), unix_now() - 61).unwrap();
    assert_eq!(start(&m, "watch"), Output::default());
    assert_eq!(spawned(), 2);
    // A `last_start` in the future (a clock set back) is due.
    write_last_start(&m.sp(), unix_now() + 10_000).unwrap();
    start(&m, "hook");
    assert_eq!(spawned(), 3);
}

#[test]
fn start_does_nothing_with_sync_off_or_unconfirmed() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    fs::write(&m.config_file, "[mail]\nhost = \"a\"\n").unwrap();
    assert_eq!(start(&m, "hook"), Output::default());
    m.config(Some("a"), "");
    m.edit_workspace(|v| v["auto_enlisted"] = serde_json::json!(true));
    assert_eq!(start(&m, "hook"), Output::default());
    assert_eq!(spawned(), 0);
    assert_eq!(read_last_start(&m.sp()), None);
    // A config that does not load.
    m.edit_workspace(|v| v["auto_enlisted"] = serde_json::json!(false));
    *host().mail.borrow_mut() = Some(Err("bad".into()));
    assert_eq!(start(&m, "hook"), Output::default());
    *host().mail.borrow_mut() = None;
    assert_eq!(spawned(), 0);
}

#[test]
fn start_logs_a_failed_spawn_with_the_origin_prefix() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    *host().spawn_fails.borrow_mut() = Some("no program".into());
    assert_eq!(start(&m, "watch"), Output::default());
    *host().spawn_fails.borrow_mut() = None;
    let log = m.errors();
    assert!(log.contains("watch: cannot start the mail sync child: "), "{log}");
    assert_eq!(log.lines().count(), 1, "{log}");
}

#[test]
fn start_refuses_a_bad_origin() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    host().spawned.borrow_mut().clear();
    for o in ["", "Hook", "a b", "x/y", "abcdefghijklmnopq"] {
        let r = start(&m, o);
        assert_eq!(r.code, 2, "{o:?}");
    }
    assert_eq!(call(&m, &["start", WS_ID]).code, 2);
    assert_eq!(spawned(), 0);
}

fn own_host(answer: Outcome) -> Own1 {
    Own1 { answer, calls: RefCell::default(), budgets: RefCell::default() }
}

#[test]
fn wake_own_prints_one_outcome_word_and_exits_0() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let words = [
        (Outcome::Woken, "woken"),
        (Outcome::Busy, "busy"),
        (Outcome::Gap, "gap"),
        (Outcome::Quiet(std::time::Duration::ZERO), "quiet"),
        (Outcome::NoPane, "no-pane"),
        (Outcome::NotLive, "not-live"),
        (Outcome::Deferred(std::time::Duration::ZERO), "deferred"),
        (Outcome::Failed("x".into()), "failed"),
    ];
    for (o, word) in words {
        let h = own_host(o);
        let r = call_with(&h, &m, &["wake-own", WS_ID, common::ALICE, "2"]);
        assert_eq!(r, Output { stdout: word.to_string(), ..Default::default() });
        assert_eq!(*h.calls.borrow(), [(common::ALICE.to_string(), Own::Try(2))]);
    }
    let h = own_host(Outcome::Deferred(std::time::Duration::ZERO));
    let r = call_with(&h, &m, &["wake-own", WS_ID, common::ALICE, "queue"]);
    assert_eq!(r.stdout, "deferred");
    assert_eq!(*h.calls.borrow(), [(common::ALICE.to_string(), Own::Queue)]);
    assert_eq!(*h.budgets.borrow(), [None]);
}

#[test]
fn wake_own_passes_the_budget_of_the_hook_to_the_host() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let h = own_host(Outcome::Woken);
    let r = call_with(&h, &m, &["wake-own", WS_ID, common::ALICE, "1", "--budget-ms", "2100"]);
    assert_eq!(r.stdout, "woken");
    assert_eq!(*h.budgets.borrow(), [Some(2100)]);
    for tail in [&["--budget-ms"][..], &["--budget-ms", "x"], &["--budget-ms", "1", "2"], &["--budget", "1"]] {
        let mut args = vec!["wake-own", WS_ID, common::ALICE, "1"];
        args.extend(tail);
        assert_eq!(call_with(&h, &m, &args).code, 2, "{tail:?}");
    }
    assert_eq!(h.calls.borrow().len(), 1);
}

#[test]
fn wake_own_with_a_bad_try_or_key_exits_non_zero_and_wakes_nothing() {
    let _g = one_at_a_time();
    let (_r, m) = machine();
    let h = own_host(Outcome::Woken);
    for (key, own) in
        [(common::ALICE, "0"), (common::ALICE, "5"), (common::ALICE, ""), (common::ALICE, "x"), ("../x", "1"), ("", "1"), ("K!", "queue")]
    {
        let r = call_with(&h, &m, &["wake-own", WS_ID, key, own]);
        assert_eq!((r.code, r.stdout.as_str()), (2, ""), "{key:?} {own:?}");
    }
    assert_eq!(call_with(&h, &m, &["wake-own", WS_ID, common::ALICE]).code, 2);
    assert!(h.calls.borrow().is_empty());
}
