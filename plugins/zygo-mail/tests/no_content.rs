#![cfg(unix)]
//! F8 (mail sync design S-C2, S§19 #24): the plugin-side walks of the seam scenarios that the binary walks of
//! `crates/zygo/tests/mail_sync_no_content.rs` cannot run (they need an in-process seam): #3 (the push race: a moved
//! branch, then 5 rejections) and #16 (the lost wakeup: a mark during the pass, a starter between the release and the
//! look). F9 adds the walks of #5 (the secret check that cannot run), #14 (the crash seams of the push, the prune and
//! the delivery), #17 (a push between the push and the prune) and #18 (a prune a year later). Each walk sends messages with a marker subject and body between members and hosts that have marker names,
//! then scans every output of the plugin pass (`common::scan`). `planted_values_are_found_in_each_output` plants one
//! value in each output and expects a finding, so a scanner that finds nothing fails. F10 adds the walk of #22 (the
//! start gap: ten starts give one child, a start 60 s later a second, a failed spawn one `errors.log` line).
//!
//! S§19 #13 at full size (1200 messages for one member, passes of 500, 500 and 200) is not walked here: it is not
//! feasible within the 10 s limit of a test. Measured in a debug build with a bulk tip of 1200 messages (one commit,
//! made with one `git hash-object` and one `git update-index`), the four native `sync` passes alone took 46.7 s and 35.9 s
//! in two runs (the scan not counted). The scaled binary walk `no_mail_content_after_import_and_prune_cap` in
//! `crates/zygo/tests/mail_sync_no_content.rs` (520 messages at the real cap of 500 candidates) stays the check of #13.
mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use common::scan::{self, Markers, Walk, PLANTS};
use common::seams::{config, count, counting, env, exclusive, hook_env, plain_env, prune_now, send_subject, sync, Clock, Hook, StubWake, T0, YEAR};
use common::{advance, tip_file, Machine, Remote, ALICE, BOB, WS_ID};
use zygo_mail::store::Paths as StorePaths;
use zygo_mail::sync::cli::sync_start;
use zygo_mail::sync::env::{Spawner, Verdict};
use zygo_mail::sync::state::mark_again;
use zygo_mail::sync::sync::{run, run_with, Mode, Opts, SyncError};
use zygo_mail::sync::sys::Secret;
use zygo_mail::sync::ulid::Ulid;

const BRANCH: &str = "zygo/mail";
const A_NAME: &str = "alice-q8x";
const B_NAME: &str = "bob-q8x";
const HOST_A: &str = "apple-q8x";
const HOST_B: &str = "birch-q8x";
const SUBJ: &str = "subj-q8x";
const BODY: &str = "body-q8x";
const MARKERS: Markers = Markers { all: &[SUBJ, BODY, A_NAME, B_NAME, HOST_A, HOST_B], content: &[SUBJ, BODY] };

/// A remote and machines A (host `apple`, member `alice`) and B (host `birch`, member `bob`), synced B, A, B so that
/// each member cache knows the other host.
fn world() -> (Remote, Vec<String>, Machine, Machine) {
    world_with("")
}

/// [`world`] with the `[mail]` lines `a_extra` on machine A.
fn world_with(a_extra: &str) -> (Remote, Vec<String>, Machine, Machine) {
    let r = Remote::new();
    let seed = scan::seed(&r);
    let a = Machine::new(&r);
    a.config(Some(HOST_A), a_extra);
    a.workspace(&[(ALICE, A_NAME)]);
    let b = Machine::new(&r);
    b.config(Some(HOST_B), "");
    b.workspace(&[(BOB, B_NAME)]);
    sync(&b);
    sync(&a);
    sync(&b);
    (r, seed, a, b)
}

/// A message from A to B with the marker subject and body, at `T0` plus `n`.
fn a_to_b(a: &Machine, n: u64) -> Ulid {
    send_subject(a, &config(a), A_NAME, (B_NAME, HOST_B), SUBJ, BODY, T0 + n)
}

fn walk<'a>(r: &'a Remote, seed: &[String], a: &'a Machine, b: &'a Machine) -> Walk<'a> {
    Walk::new(r, MARKERS, seed.to_vec()).machine(a, &[A_NAME], &[HOST_A]).machine(b, &[B_NAME], &[HOST_B])
}

#[test] // S§19 #3 and #24: a moved branch (A retries on the new tip), then 5 rejections (A stops)
fn no_content_after_the_push_race() {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    let (r, b) = (Arc::new(r), Arc::new(b));
    let counts = Arc::new(Mutex::new(BTreeMap::new()));
    a_to_b(&a, 1);
    send_subject(&b, &config(&b), B_NAME, (A_NAME, HOST_A), SUBJ, BODY, T0 + 2);
    let b2 = b.clone();
    let h = counting(counts.clone(), move |p, n| {
        if p == "before_push" && n == 1 {
            run(&plain_env(&b2), WS_ID, Mode::Child).unwrap();
        }
    });
    let rep = run(&hook_env(&a, h), WS_ID, Mode::Cli).unwrap();
    assert_eq!((rep.passes, counts.lock().unwrap()["before_push"]), (1, 2));
    let mut w = walk(&r, &seed, &a, &b);
    // Five rejections: the branch moves at each push.
    let id = a_to_b(&a, 3);
    let made = Arc::new(Mutex::new(Vec::new()));
    let (r2, made2) = (r.clone(), made.clone());
    let h = counting(Arc::default(), move |p, _| {
        if p == "before_push" {
            made2.lock().unwrap().push(advance(&r2, BRANCH));
        }
    });
    let e = run(&hook_env(&a, h), WS_ID, Mode::Cli).unwrap_err();
    assert_eq!(e.exit_code(Mode::Cli), 1);
    assert_eq!(made.lock().unwrap().len(), 5);
    assert!(tip_file(&r, BRANCH, &format!("{B_NAME}@{HOST_B}/{id}.json")).is_none());
    w.made(made.lock().unwrap().clone());
    w.finish();
}

#[test] // S§19 #16 and #24: a mark during the pass; a starter between the release and the look
fn no_content_after_the_lost_wakeup_walk() {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    let a = Arc::new(a);
    let a2 = a.clone();
    let h = counting(Arc::default(), move |p, n| {
        if p == "before_release" && n == 1 {
            a_to_b(&a2, 1);
            assert_eq!(run(&plain_env(&a2), WS_ID, Mode::Child), Err(SyncError::Busy));
        }
    });
    assert_eq!(run(&hook_env(&a, h), WS_ID, Mode::Child).unwrap().passes, 2);
    let a3 = a.clone();
    let h = counting(Arc::default(), move |p, n| {
        if p == "after_release" && n == 1 {
            a_to_b(&a3, 2);
            assert_eq!(run(&plain_env(&a3), WS_ID, Mode::Child).unwrap().passes, 1);
        }
    });
    assert_eq!(run(&hook_env(&a, h), WS_ID, Mode::Child).unwrap().passes, 1);
    let a4 = a.clone();
    let h = counting(Arc::default(), move |p, n| {
        if p == "after_release" && n == 1 {
            a_to_b(&a4, 3);
            mark_again(&a4.sp()).unwrap();
        }
    });
    assert_eq!(run(&hook_env(&a, h), WS_ID, Mode::Child).unwrap().passes, 2);
    sync(&b);
    walk(&r, &seed, &a, &b).finish();
}

#[test] // S§19 #24: a planted value in each output is found
fn planted_values_are_found_in_each_output() {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    a_to_b(&a, 1);
    sync(&a);
    sync(&b);
    let w = walk(&r, &seed, &a, &b);
    let (_, clean) = w.scan();
    assert!(clean.is_empty(), "{clean:#?}");
    assert_eq!(w.planted().len(), PLANTS);
}

#[test] // S§19 #24: `finish` fails on a planted value
#[should_panic(expected = "forbidden values in the outputs of the walk")]
fn finish_fails_when_a_value_is_planted() {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    a_to_b(&a, 1);
    sync(&a);
    let w = walk(&r, &seed, &a, &b);
    w.planted();
    w.finish();
}

#[test] // the allowed forms are not findings: the message sits in the outbox of A and in the maildir of B
fn content_in_the_allowed_places_is_not_a_finding() {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    a_to_b(&a, 1);
    assert!(std::fs::read_dir(a.sp().outbox).unwrap().any(|e| e.unwrap().path().extension().is_some_and(|x| x == "json")));
    sync(&a);
    sync(&b);
    let dir = b.sp().mail.join(BOB).join("new");
    let text = std::fs::read_dir(dir).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect::<String>();
    assert!(text.contains(BODY) && text.contains(SUBJ), "{text}");
    walk(&r, &seed, &a, &b).finish();
}

/// The end of a walk: the scan finds nothing, or (`planted`) it finds the value planted in each of its outputs.
fn done(w: Walk, planted: bool) {
    if planted {
        assert_eq!(w.planted().len(), PLANTS);
    } else {
        w.finish();
    }
}

/// S§19 #5: a secret check that cannot run (two causes) keeps the message; the next pass sends it.
fn secret_stop(planted: bool) {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    let id = a_to_b(&a, 1);
    for cause in ["secret_timeout", "act_lite_store"] {
        *common::host().secret.borrow_mut() = Some(Secret::CouldNotRun(cause.into()));
        run(&plain_env(&a), WS_ID, Mode::Cli).unwrap();
        assert!(a.errors().contains(&format!("secret check could not run: {cause}")), "{}", a.errors());
        assert!(tip_file(&r, BRANCH, &format!("{B_NAME}@{HOST_B}/{id}.json")).is_none());
    }
    *common::host().secret.borrow_mut() = None;
    assert_eq!(sync(&a).pushed, 1);
    sync(&b);
    done(walk(&r, &seed, &a, &b), planted);
}

#[test] // S§19 #5 and #24
fn no_content_after_the_secret_stop() {
    secret_stop(false);
}

#[test] // S§19 #24: a planted value in each output of the walk of #5 is found
fn planted_values_are_found_after_the_secret_stop() {
    secret_stop(true);
}

/// S§19 #14: a crash after the push and before the outbox delete, then a prune, then the delivery crash at each step.
fn crash_seams(planted: bool) {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    a_to_b(&a, 1);
    let h = Hook::crash_at("before_outbox_delete");
    run(&env(&a, h, Clock::at(T0), Verdict::Local, StubWake::busy()), WS_ID, Mode::Cli).unwrap_err();
    sync(&b);
    prune_now(&b, T0);
    sync(&b);
    assert_eq!(sync(&a).pushed, 1);
    sync(&b);
    for (i, point) in ["after_incoming", "after_log", "after_new", "after_ack"].into_iter().enumerate() {
        a_to_b(&a, 10 + i as u64);
        sync(&a);
        let h = Hook::crash_at(point);
        run(&env(&b, h, Clock::at(T0), Verdict::Local, StubWake::busy()), WS_ID, Mode::Cli).unwrap_err();
        sync(&b);
    }
    done(walk(&r, &seed, &a, &b), planted);
}

#[test] // S§19 #14 and #24
fn no_content_after_the_crash_seams() {
    crash_seams(false);
}

#[test] // S§19 #24: a planted value in each output of the walk of #14 is found
fn planted_values_are_found_after_the_crash_seams() {
    crash_seams(true);
}

/// S§19 #17: a pass that pushes and then prunes (forced: the 1000-commit due point would add 1000 commits to scan)
/// keeps the pushed message; then a push between the push and the prune push loses the lease, and the next pass prunes.
fn push_then_prune(planted: bool) {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    a_to_b(&a, 1);
    sync(&a);
    sync(&b);
    a_to_b(&a, 2);
    let forced = Opts { prune: true };
    assert_eq!(run_with(&plain_env(&a), WS_ID, Mode::Cli, &forced).unwrap().pushed, 1);
    assert_eq!(count(&r), 1);
    sync(&b);
    a_to_b(&a, 3);
    let (r, moved) = (Arc::new(r), Arc::new(Mutex::new(Vec::new())));
    let (r2, m2) = (r.clone(), moved.clone());
    let h = Hook::new(move |p| {
        if p == "before_prune_push" {
            m2.lock().unwrap().push(advance(&r2, BRANCH));
        }
        Ok(())
    });
    assert_eq!(run_with(&hook_env(&a, h), WS_ID, Mode::Cli, &forced).unwrap().pushed, 1);
    assert_eq!(moved.lock().unwrap().len(), 1);
    assert!(count(&r) > 1); // the prune lost the lease
    prune_now(&a, T0); // the next pass prunes again
    assert_eq!(count(&r), 1);
    sync(&b);
    let mut w = walk(&r, &seed, &a, &b);
    w.made(moved.lock().unwrap().clone());
    done(w, planted);
}

#[test] // S§19 #17 and #24
fn no_content_after_a_push_between_the_push_and_the_prune() {
    push_then_prune(false);
}

#[test] // S§19 #24: a planted value in each output of the walk of #17 is found
fn planted_values_are_found_after_a_push_between_the_push_and_the_prune() {
    push_then_prune(true);
}

/// S§19 #18: a machine A with a `keep` of one day prunes a year later; a message that no ack lists survives.
fn year_later(planted: bool) {
    let _g = exclusive();
    let (r, seed, a, b) = world_with("keep = \"1d\"\n");
    send_subject(&b, &config(&b), B_NAME, (A_NAME, HOST_A), SUBJ, BODY, T0 + 1);
    sync(&b); // B is idle from here
    a_to_b(&a, 2);
    a_to_b(&a, 3);
    sync(&a);
    prune_now(&a, T0 + YEAR);
    assert_eq!(count(&r), 1);
    for m in [&b, &b, &a] {
        run(&env(m, Hook::none(), Clock::at(T0 + YEAR), Verdict::Local, StubWake::busy()), WS_ID, Mode::Cli).unwrap();
    }
    done(walk(&r, &seed, &a, &b), planted);
}

#[test] // S§19 #18 and #24
fn no_content_after_the_prune_a_year_later() {
    year_later(false);
}

#[test] // S§19 #24: a planted value in each output of the walk of #18 is found
fn planted_values_are_found_after_the_prune_a_year_later() {
    year_later(true);
}

/// The spawn seam of #22: records each child that a start asks for; fails with `fails` when set.
#[derive(Clone, Default)]
struct Children {
    started: Arc<Mutex<Vec<String>>>,
    fails: Arc<Mutex<bool>>,
}
impl Spawner for Children {
    fn spawn_sync(&self, ws_id: &str) -> std::io::Result<()> {
        self.started.lock().unwrap().push(ws_id.to_string());
        if *self.fails.lock().unwrap() {
            return Err(std::io::Error::other("no program"));
        }
        Ok(())
    }
}

/// One start of the sync child by the gap, the clock fixed at `secs`. It calls `sync_start`, which the entry `start` of
/// the verb `mail` calls with `Env::production`; the verb cannot take the spawn seam of [`Children`], so the walk
/// does not go through it.
fn start_at(m: &Machine, kids: &Children, secs: u64, origin: &str) {
    let mut e = env(m, Hook::none(), Clock::at(secs), Verdict::Local, StubWake::busy());
    e.spawner = Box::new(kids.clone());
    let ws = StorePaths { root: &m.paths.workspaces, id: WS_ID }.read_workspace().unwrap().unwrap();
    sync_start(&e, &ws, origin);
}

/// S§19 #22: the start gap and the failed start. Ten starts give one child; a start 60 s later gives a second; a failed
/// spawn gives one `errors.log` line.
fn start_gap(planted: bool) {
    let _g = exclusive();
    let (r, seed, a, b) = world();
    // The message exists before the starts, so a start that leaked it would show in the walk.
    a_to_b(&a, 1);
    let kids = Children::default();
    for _ in 0..10 {
        start_at(&a, &kids, T0, "hook");
    }
    assert_eq!(kids.started.lock().unwrap().len(), 1);
    start_at(&a, &kids, T0 + 59, "hook");
    assert_eq!(kids.started.lock().unwrap().len(), 1, "inside the gap");
    start_at(&a, &kids, T0 + 60, "watch");
    assert_eq!(*kids.started.lock().unwrap(), [WS_ID, WS_ID]);
    *kids.fails.lock().unwrap() = true;
    start_at(&a, &kids, T0 + 120, "watch");
    assert_eq!(kids.started.lock().unwrap().len(), 3);
    let log = a.errors();
    let lines: Vec<&str> = log.lines().filter(|l| l.contains("cannot start the mail sync child")).collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains("watch: cannot start the mail sync child: no program"), "{log}");
    sync(&a);
    sync(&b);
    done(walk(&r, &seed, &a, &b), planted);
}

#[test] // S§19 #22 and #24
fn no_content_after_the_start_gap_and_the_failed_start() {
    start_gap(false);
}

#[test] // S§19 #24: a planted value in each output of the walk of #22 is found
fn planted_values_are_found_after_the_start_gap_and_the_failed_start() {
    start_gap(true);
}
