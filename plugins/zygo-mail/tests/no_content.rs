#![cfg(unix)]
//! F8 (mail sync design S-C2, S§19 #24): the plugin-side walks of the seam scenarios that the binary walks of
//! `crates/zygo/tests/mail_sync_no_content.rs` cannot run (they need an in-process seam): #3 (the push race: a moved
//! branch, then 5 rejections) and #16 (the lost wakeup: a mark during the pass, a starter between the release and the
//! look). Each walk sends messages with a marker subject and body between members and hosts that have marker names,
//! then scans every output of the plugin pass (`common::scan`). `planted_values_are_found_in_each_output` plants one
//! value in each output and expects a finding, so a scanner that finds nothing fails.
mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use common::scan::{self, Markers, Walk, PLANTS};
use common::seams::{config, counting, exclusive, hook_env, plain_env, send_subject, sync, T0};
use common::{advance, tip_file, Machine, Remote, ALICE, BOB, WS_ID};
use zygo_mail::sync::state::mark_again;
use zygo_mail::sync::sync::{run, Mode, SyncError};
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
    let r = Remote::new();
    let seed = scan::seed(&r);
    let a = Machine::new(&r);
    a.config(Some(HOST_A), "");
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
