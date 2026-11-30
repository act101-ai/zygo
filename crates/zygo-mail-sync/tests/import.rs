//! MS-12: import (mail sync design S§8.5, S§6.2, S-C5, S-C8; S§19 #12, #13, #14, #15). No test depends on wall-clock time.
#![cfg(unix)]

mod common;

use common::*;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use ulid::Ulid;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_mail_sync::branch::ensure_worktree;
use zygo_mail_sync::env::{Crash, NoSeam, Seam};
use zygo_mail_sync::import::*;
use zygo_mail_sync::state::{imported_append, imported_load, SyncPaths};
use zygo_workspace::state::{MemberRecord, Phase, Store};

const KEY: &str = "kbbbbbbbb"; // bob's pane key
fn u(n: u64) -> Ulid {
    Ulid::from_parts(1_764_000_000_000 + n, n as u128)
}
fn file(id: Ulid) -> String {
    format!("{id}.json")
}
/// A valid message from alice@a.
fn msg(id: Ulid, to: &str) -> Vec<u8> {
    format!(r#"{{"version":1,"id":"{id}","from":"alice@a","to":"{to}","sent_at":"2026-11-25T10:00:00Z","subject":"s","body":"b"}}"#).into_bytes()
}
/// Odd key order, whitespace, an unknown key and a final newline.
fn odd(id: Ulid) -> Vec<u8> {
    format!("{{ \"body\" : \"b\",\n  \"to\":\"bob@b\", \"x-extra\": [1, {{\"k\": null}}],\t\"version\": 1, \"subject\":\"s\",\"id\":\"{id}\",\"from\":\"alice@a\",\"sent_at\":\"2026-11-25T10:00:00Z\" }}\n").into_bytes()
}
/// check_message for a 100644 blob under bob@b named by `id`, with its real size.
fn check(id: Ulid, bytes: &[u8]) -> Result<(), &'static str> {
    check_message("bob@b", &file(id), "100644", "blob", bytes.len() as u64, bytes)
}
/// msg(u(1), "bob@b") with `field` set to `value` (serde_json in the test only).
fn with(field: &str, value: serde_json::Value) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_slice(&msg(u(1), "bob@b")).unwrap();
    v[field] = value;
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn constants_have_the_spec_values() {
    assert_eq!(CANDIDATE_CAP, 500);
    assert_eq!(MESSAGE_MAX, 8388608);
    assert_eq!(MESSAGE_MAX, zygo_workspace::mail::store::FILE_MAX);
}

#[test]
fn check_message_accepts_any_key_order_and_unknown_keys() {
    assert_eq!(check(u(1), &msg(u(1), "bob@b")), Ok(()));
    assert_eq!(check(u(1), &odd(u(1))), Ok(()));
}

#[test]
fn check_message_names_the_first_failed_check() {
    let m = msg(u(1), "bob@b");
    let f = file(u(1));
    let n = m.len() as u64;
    assert_eq!(check_message("bob@b", &f, "120000", "blob", n, &m), Err("mode"));
    assert_eq!(check_message("bob@b", &f, "160000", "commit", u64::MAX, b""), Err("mode"));
    assert_eq!(check_message("bob@b", &f, "040000", "tree", u64::MAX, b""), Err("mode"));
    assert_eq!(check_message("bob@b", &f, "100755", "blob", n, &m), Err("mode"));
    assert_eq!(check_message("bob@b", &f, "100644", "tree", n, &m), Err("mode"));
    assert_eq!(check_message("bob@b", &f, "120000", "blob", n, b"{bad"), Err("mode")); // first failure wins
    for bad in ["..", "x.json", "01arz3ndektsv4rrffq69g5fav.json", "01ARZ3NDEKTSV4RRFFQ69G5FAV", "../01ARZ3NDEKTSV4RRFFQ69G5FAV.json"] {
        assert_eq!(check_message("bob@b", bad, "100644", "blob", n, &m), Err("name"), "{bad:?}");
    }
    assert_eq!(check_message("bob@b", &f, "100644", "blob", 8388609, &m), Err("size"));
    assert_eq!(check_message("bob@b", &f, "100644", "blob", 8388608, &m), Ok(()));
    for bad in [&b"{bad"[..], b"", b"[1]", b"null", br#"[1,"01ARZ3NDEKTSV4RRFFQ69G5FAV","alice@a","bob@b","2026-11-25T10:00:00Z","s","b"]"#] {
        assert_eq!(check(u(1), bad), Err("json"), "{:?}", String::from_utf8_lossy(bad));
    }
    let mut missing: serde_json::Value = serde_json::from_slice(&m).unwrap();
    missing.as_object_mut().unwrap().remove("body");
    assert_eq!(check(u(1), &serde_json::to_vec(&missing).unwrap()), Err("json"));
    let dup = format!(
        r#"{{"version":1,"id":"{}","id":"{}","from":"alice@a","to":"bob@b","sent_at":"2026-11-25T10:00:00Z","subject":"s","body":"b"}}"#,
        u(1),
        u(1)
    );
    assert_eq!(check(u(1), dup.as_bytes()), Err("json"));
    assert_eq!(check(u(1), &with("version", 2.into())), Err("version"));
    assert_eq!(check(u(1), &with("version", "1".into())), Err("json"));
    assert_eq!(check(u(1), &with("id", u(2).to_string().into())), Err("id"));
    assert_eq!(check(u(1), &with("to", "eve@b".into())), Err("to"));
    assert_eq!(check(u(1), &with("to", "bob".into())), Err("to"));
    for bad in ["alice", "cli@a", "zygo@a", "alice@A", "@a", "alice@"] {
        assert_eq!(check(u(1), &with("from", bad.into())), Err("from"), "{bad}");
    }
    assert_eq!(check(u(1), &with("sent_at", "yesterday".into())), Err("sent-at"));
}

#[test]
fn check_message_limits_are_bytes_not_characters() {
    assert_eq!(check(u(1), &with("subject", "a".repeat(200).into())), Ok(()));
    assert_eq!(check(u(1), &with("subject", "é".repeat(100).into())), Ok(())); // 200 bytes
    assert_eq!(check(u(1), &with("subject", "é".repeat(101).into())), Err("subject")); // 101 chars, 202 bytes
    assert_eq!(check(u(1), &with("body", "é".repeat(524288).into())), Ok(())); // 1048576 bytes
    assert_eq!(check(u(1), &with("body", format!("{}a", "é".repeat(524288)).into())), Err("body"));
}

#[test]
fn check_message_refuses_a_hostile_sent_at() {
    for good in
        ["2026-11-25T10:00:00Z", "2026-11-25t10:00:00z", "2026-11-25T10:00:00.123456789+05:30", "2024-02-29T23:59:60-00:00", "2000-02-29T00:00:00Z"]
    {
        assert_eq!(check(u(1), &with("sent_at", good.into())), Ok(()), "{good}");
    }
    for bad in [
        "",
        "2026-11-25T10:00:00",
        "2026-11-25 10:00:00Z",
        "2026-02-29T10:00:00Z",
        "1900-02-29T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-00-10T00:00:00Z",
        "2026-11-31T00:00:00Z",
        "2026-11-00T00:00:00Z",
        "2026-11-25T24:00:00Z",
        "2026-11-25T10:60:00Z",
        "2026-11-25T10:00:61Z",
        "2026-11-25T10:00:00+24:00",
        "2026-11-25T10:00:00+05:60",
        "2026-11-25T10:00:00.Z",
        "+2026-11-25T10:00:00Z",
        "２026-11-25T10:00:00Z",
        "2026-11-25T10:00:00Z\n",
        "2026-11-25T10:00:00ZZ",
        "26-11-25T10:00:00Z",
    ] {
        assert_eq!(check(u(1), &with("sent_at", bad.into())), Err("sent-at"), "{bad:?}");
    }
}

fn paths(p: &Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}
/// The state `app` of workspace [`WS_ID`] under `p` (identity fields as `Machine::workspace`), with exactly the member
/// records `(pane key, name)` (M§5: a delivery needs one).
fn record(p: &Paths, members: &[(&str, &str)]) {
    Store::open(p, WS_ID)
        .update(Duration::from_secs(10), &mut |ws| {
            ws.name = "app".into();
            ws.common_dir = "/srv/app/.git".into();
            ws.main_root = "/srv/app".into();
            ws.tmux_session = "zygo-app".into();
            ws.loadout = "solo".into();
            ws.phase = Phase::Up;
            ws.members.clear();
            for (key, name) in members {
                let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
                m.name = Some(name.to_string());
                ws.members.insert(key.to_string(), m);
            }
            Ok(())
        })
        .unwrap();
}
/// `sp` and the workspace store on a fresh TempDir (no git): bob's record, and `mail/`, `mail/sync/` and `incoming/`
/// made.
fn local() -> (tempfile::TempDir, SyncPaths, Store) {
    let t = tempfile::TempDir::new().unwrap();
    let p = paths(t.path());
    record(&p, &[(KEY, "bob")]);
    let sp = SyncPaths::new(&p, WS_ID).unwrap();
    for d in [&sp.mail, &sp.sync, &sp.incoming] {
        zygo_workspace::mail::ensure_mail_root(d).unwrap();
    }
    let store = Store::open(&p, WS_ID);
    assert_eq!(store.dir().join("mail"), sp.mail);
    (t, sp, store)
}
fn staged(sp: &SyncPaths, name: &str, bytes: &[u8]) {
    zygo_workspace::mail::store::write_synced(&sp.incoming.join(name), bytes).unwrap();
}
/// The blob ids of `all`, from one `git hash-object -w --stdin-paths` over files in a TempDir.
fn blobs(m: &Machine, all: &[Vec<u8>]) -> Vec<String> {
    let t = tempfile::TempDir::new().unwrap();
    let mut list = String::new();
    for (i, b) in all.iter().enumerate() {
        let p = t.path().join(i.to_string());
        fs::write(&p, b).unwrap();
        list.push_str(&format!("{}\n", p.display()));
    }
    git_in(&m.root, &["hash-object", "-w", "--stdin-paths"], list.as_bytes()).lines().map(String::from).collect()
}
/// The sync paths of machine `m` (its `Machine::new` folder), checked against `m.wt` and `mail_dir`.
fn sync_paths(m: &Machine) -> SyncPaths {
    let p = paths(m.root.parent().unwrap());
    let sp = SyncPaths::new(&p, WS_ID).unwrap();
    m.workspace(&[(KEY, "bob"), ("kcccccccc", "carol")]); // the workspace exists (MS-21 review R2-1)
    assert_eq!(sp.worktree, m.wt);
    assert_eq!(sp.mail, zygo_workspace::mail::mail_dir(&p, WS_ID));
    assert_eq!(sp.mail, Store::open(&m.paths, WS_ID).dir().join("mail"));
    sp
}
fn new_dir(sp: &SyncPaths) -> PathBuf {
    sp.mail.join(KEY).join("new")
}
fn bob() -> Vec<Target> {
    vec![Target { name: "bob".into(), pane_key: KEY.into() }]
}
/// The tip whose tree is `ZYGO-MAIL` plus each `(folder, tree id)` (given in name order); the worktree points at it.
fn tip(m: &Machine, folders: &[(&str, String)]) -> String {
    let mark = blob(&m.root, b"1\n");
    let mut e: Vec<(&str, &[u8], &str)> = vec![("100644", b"ZYGO-MAIL", &mark)];
    for (name, t) in folders {
        e.push(("40000", name.as_bytes(), t));
    }
    let c = commit_tree(&m.root, &tree_literally(&m.root, &e), None);
    ensure_worktree(&m.root, &m.wt, &c, far()).unwrap();
    c
}
/// One folder tree of valid messages `msg(id, to)`.
fn folder(m: &Machine, to: &str, ids: &[Ulid]) -> String {
    let bs: Vec<(String, String)> = ids.iter().map(|id| (file(*id), blob(&m.root, &msg(*id, to)))).collect();
    tree_literally(&m.root, &bs.iter().map(|(n, b)| ("100644", n.as_bytes(), b.as_str())).collect::<Vec<_>>())
}
struct CrashAt(&'static str);
impl Seam for CrashAt {
    fn at(&self, p: &'static str) -> Result<(), Crash> {
        if p == self.0 {
            Err(Crash(p))
        } else {
            Ok(())
        }
    }
}
/// `run` with host list `hosts`, targets `bob()`, deadline `far()`; returns the result and the log lines. It checks
/// that `read` is there exactly when a message was delivered and holds the record of each delivered key (no test
/// changes the records during a run), then sets it to `None` so a test compares the rest.
fn go(
    m: &Machine,
    sp: &SyncPaths,
    tip: &str,
    hosts: &[&str],
    ack: &BTreeSet<Ulid>,
    max: u32,
    seam: &dyn Seam,
) -> (Result<Imported, Crash>, Vec<String>) {
    let hosts: Vec<String> = hosts.iter().map(|h| h.to_string()).collect();
    let mut lines = Vec::new();
    let r = run(sp, &Store::open(&m.paths, WS_ID), &m.wt, tip, &hosts, &bob(), ack, &mut BTreeSet::new(), max, far(), seam, &mut |l| {
        lines.push(l.to_string())
    });
    let r = r.map(|mut i| {
        let read = i.read.take();
        assert_eq!(read.is_some(), !i.delivered.is_empty(), "read {read:?}");
        for (k, _) in &i.delivered {
            assert!(read.as_ref().is_some_and(|ws| ws.members.contains_key(k)), "{k} not in the read");
        }
        i
    });
    (r, lines)
}
/// Every path under `dir`, links not followed.
fn all_files(dir: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if fs::symlink_metadata(&p).unwrap().is_dir() {
            out.extend(all_files(&p));
        }
        out.insert(p);
    }
    out
}
fn log_line(id: Ulid, check: &str) -> String {
    format!("mail sync: import {id}: {check}")
}

#[test]
fn delivers_the_blob_bytes_unchanged() {
    // S§6.2, S§19 #1 delivery part
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let b = odd(u(1));
    let f = tree_literally(&m.root, &[("100644", file(u(1)).as_bytes(), &blob(&m.root, &b))]);
    let t = tip(&m, &[("bob@b", f)]);
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![(KEY.into(), u(1))], acked: vec![u(1)], left: 0 }));
    assert_eq!(fs::read(new_dir(&sp).join(file(u(1)))).unwrap(), b);
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
    assert_eq!(names(&sp.incoming), Vec::<String>::new());
    assert_eq!(imported_load(&sp).unwrap(), HashSet::from([u(1)]));
    assert!(lines.is_empty());
}

#[test]
fn hostile_entries_are_acked_not_delivered() {
    // S§19 #12 delivery part, S-C5
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let ln = blob(&m.root, b"/etc/passwd");
    let big = blob(&m.root, &vec![b' '; 9 * 1024 * 1024]);
    let wrong_id = blob(&m.root, &msg(u(99), "bob@b"));
    let wrong_to = blob(&m.root, &msg(u(5), "eve@b"));
    let bad = blob(&m.root, b"{not json");
    let names_: Vec<String> = (1..=6).map(|n| file(u(n))).collect();
    let f = tree_literally(
        &m.root,
        &[
            ("120000", names_[0].as_bytes(), &ln),
            ("160000", names_[1].as_bytes(), "0123456789abcdef0123456789abcdef01234567"),
            ("100644", names_[2].as_bytes(), &big),
            ("100644", names_[3].as_bytes(), &wrong_id),
            ("100644", names_[4].as_bytes(), &wrong_to),
            ("100644", names_[5].as_bytes(), &bad),
        ],
    );
    let t = tip(&m, &[("bob@b", f)]);
    let before = all_files(m.root.parent().unwrap());
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: (1..=6).map(u).collect(), left: 0 }));
    assert_eq!(
        lines,
        [log_line(u(1), "mode"), log_line(u(2), "mode"), log_line(u(3), "size"), log_line(u(4), "id"), log_line(u(5), "to"), log_line(u(6), "json")]
    );
    assert!(!sp.mail.join(KEY).exists());
    for p in all_files(m.root.parent().unwrap()).difference(&before) {
        // a new parent of mail/sync/ is allowed
        assert!(p.starts_with(&sp.sync) || sp.sync.starts_with(p), "{p:?}");
    }
    assert_eq!(imported_load(&sp).unwrap(), (1..=6).map(u).collect::<HashSet<_>>());
}

#[test]
fn hostile_names_never_reach_a_path() {
    // review focus 8
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let ok = blob(&m.root, &msg(u(1), "bob@b"));
    let inner = tree_literally(&m.root, &[("100644", b"x", &ok)]);
    let long = [b'x'; 300];
    let f = tree_literally(
        &m.root,
        &[
            ("100644", file(u(1)).as_bytes(), &ok),
            ("40000", file(u(2)).as_bytes(), &inner),
            ("100644", b"..", &ok),
            ("100644", b"a\tb", &ok),
            ("100644", b"a\nb", &ok),
            ("100644", &long, &ok),
            ("100644", b"\xff\xfe", &ok),
            ("100644", b"01arz3ndektsv4rrffq69g5fav.json", &ok),
        ],
    );
    let t = tip(&m, &[("bob@b", f)]);
    let before = all_files(m.root.parent().unwrap());
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![(KEY.into(), u(1))], acked: vec![u(1), u(2)], left: 0 }));
    assert_eq!(lines, [log_line(u(2), "mode")]);
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
    for p in all_files(m.root.parent().unwrap()).difference(&before) {
        let md = sp.mail.join(KEY);
        // `mail/lock`: the M§5 lock the delivery takes (FX-24); it names no remote value.
        assert!(p.starts_with(&sp.sync) || p.starts_with(&md) || sp.sync.starts_with(p) || md.starts_with(p) || *p == sp.mail.join("lock"), "{p:?}");
    }
}

#[test] // S§19 #13 at the import: a run stops at CANDIDATE_CAP; the next runs take the rest, each once, in ULID order.
        // A run here starts with CANDIDATE_CAP - 5 ULIDs of other folders taken (as an earlier attempt of its pass
        // leaves them, FX-40), so the cap is met after 5 candidates and not after 500 deliveries. The counts of S§19
        // #13 itself (1200 messages: 500, 500, 200 at the real cap, through the sync) are walked in
        // `crates/zygo/tests/mail_sync_no_content.rs` (#13) and `sync_pass.rs`
        // `one_pass_reads_at_most_500_candidates_across_moved_attempts`.
fn the_cap_gives_cap_per_run_and_all_once_after_three() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let ids: Vec<Ulid> = (1..=12).map(u).collect();
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &ids))]);
    let others: BTreeSet<Ulid> = (5001..=5000 + CANDIDATE_CAP as u64 - 5).map(u).collect();
    let mut ack = BTreeSet::new();
    let mut got = Vec::new();
    for (want, left) in [(5, 1), (5, 1), (2, 0)] {
        let mut taken = others.clone();
        let mut lines = Vec::new();
        let res = run(&sp, &Store::open(&m.paths, WS_ID), &m.wt, &t, &["b".into()], &bob(), &ack, &mut taken, 5000, far(), &NoSeam, &mut |l| {
            lines.push(l.to_string())
        })
        .unwrap();
        assert_eq!((res.delivered.len(), res.acked.len(), res.left), (want, want, left));
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(taken.len(), others.len() + want);
        got.extend(res.delivered.iter().map(|(_, id)| *id));
        ack.extend(res.acked);
    }
    assert_eq!(got, ids); // each once, in ULID order
    assert_eq!(names(&new_dir(&sp)).len(), 12);
}

#[test] // FX-40 (S-F2), S§8.5: the ULIDs taken are one set for the pass; a later call of the same pass reads no ULID of
        // the set again and a new one only while the set holds fewer than CANDIDATE_CAP
fn import_cap_is_kept_across_calls_of_one_pass() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let ids: Vec<Ulid> = (1..=10).map(u).collect();
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &ids))]);
    let mut taken: BTreeSet<Ulid> = (5001..=5000 + CANDIDATE_CAP as u64 - 2).map(u).collect();
    let call = |taken: &mut BTreeSet<Ulid>| {
        let mut lines = Vec::new();
        let res =
            run(&sp, &Store::open(&m.paths, WS_ID), &m.wt, &t, &["b".into()], &bob(), &BTreeSet::new(), taken, 5000, far(), &NoSeam, &mut |l| {
                lines.push(l.to_string())
            })
            .unwrap();
        assert!(lines.is_empty(), "{lines:?}");
        res
    };
    let res = call(&mut taken);
    assert_eq!(res.delivered, vec![(KEY.to_string(), u(1)), (KEY.to_string(), u(2))]);
    assert!(res.left >= 1);
    assert_eq!(taken.len(), CANDIDATE_CAP);
    assert!(taken.contains(&u(1)) && taken.contains(&u(2)) && !taken.contains(&u(3)));
    let res = call(&mut taken);
    assert_eq!((res.delivered, res.acked), (vec![], vec![]));
    assert_eq!(names(&new_dir(&sp)), [file(u(1)), file(u(2))]);
}

#[test]
fn a_ulid_in_the_imported_log_is_acked_not_delivered() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    imported_append(&sp, u(1)).unwrap();
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![u(1)], left: 0 }));
    assert!(lines.is_empty());
    assert!(!new_dir(&sp).exists());
}

#[test]
fn a_full_inbox_leaves_the_message_unacked() {
    // S§19 #15
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    fs::create_dir_all(new_dir(&sp)).unwrap();
    fs::write(new_dir(&sp).join(file(u(90))), b"{}").unwrap();
    fs::write(new_dir(&sp).join(file(u(91))), b"{}").unwrap();
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 2, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }));
    assert!(lines.is_empty());
    assert!(!imported_load(&sp).unwrap().contains(&u(1)));
    assert!(!sp.incoming.exists() || names(&sp.incoming).is_empty());
    fs::remove_file(new_dir(&sp).join(file(u(90)))).unwrap(); // bob reads one
    let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 2, &NoSeam);
    assert_eq!(res.unwrap().delivered, [(KEY.to_string(), u(1))]);
}

#[test]
fn a_crash_after_each_delivery_step_gives_one_file() {
    // S§19 #14 delivery part
    for (point, staged) in [("after_incoming", true), ("after_log", true), ("after_new", false), ("after_ack", false)] {
        // FX-30: step 5 gives the key and ULID of the file it moves into `new/`.
        let finished: Vec<(String, Ulid)> = staged.then(|| (KEY.to_string(), u(1))).into_iter().collect();
        let r = Remote::new();
        let m = Machine::new(&r);
        let sp = sync_paths(&m);
        let b = msg(u(1), "bob@b");
        let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
        assert_eq!(go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &CrashAt(point)).0, Err(Crash(point)));
        assert_eq!(finish_incoming(&sp, &Store::open(&m.paths, WS_ID)).unwrap(), finished, "{point}");
        let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
        assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![u(1)], left: 0 }), "{point}");
        assert_eq!(names(&new_dir(&sp)), [file(u(1))], "{point}");
        assert_eq!(fs::read(new_dir(&sp).join(file(u(1)))).unwrap(), b, "{point}");
        assert_eq!(names(&sp.incoming), Vec::<String>::new(), "{point}");
        assert_eq!(fs::read_to_string(&sp.imported).unwrap().matches(&u(1).to_string()).count(), 1, "{point}");
    }
}

#[test]
fn finish_incoming_with_the_ulid_logged_and_the_target_present() {
    // review focus 17
    let (_t, sp, store) = local();
    let b = msg(u(1), "bob@b");
    staged(&sp, &format!("{KEY}.{}.json", u(1)), &b);
    imported_append(&sp, u(1)).unwrap();
    fs::create_dir_all(new_dir(&sp)).unwrap();
    fs::write(new_dir(&sp).join(file(u(1))), &b).unwrap();
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming), Vec::<String>::new());
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
    assert_eq!(fs::read_to_string(&sp.imported).unwrap(), format!("{}\n", u(1)));
}

#[test]
fn finish_incoming_after_a_torn_log() {
    // review focus 17, the MS-12 half
    let (_t, sp, store) = local();
    fs::write(&sp.imported, &u(2).to_string()[..20]).unwrap();
    staged(&sp, &format!("{KEY}.{}.json", u(1)), &msg(u(1), "bob@b"));
    assert_eq!(finish_incoming(&sp, &store).unwrap(), [(KEY.to_string(), u(1))]);
    assert_eq!(imported_load(&sp).unwrap(), HashSet::from([u(1)]));
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
}

#[test]
fn incoming_is_never_swept() {
    let (_t, sp, store) = local();
    for n in ["notes.txt".to_string(), format!("{KEY}.bad.json"), format!("KBBBBBBBB.{}.json", u(1))] {
        staged(&sp, &n, b"{}");
    }
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming).len(), 3);
    zygo_workspace::mail::store::sweep(&sp.mail, Duration::ZERO, SystemTime::now() + Duration::from_secs(365 * 86400));
    assert_eq!(names(&sp.incoming).len(), 3);
}

#[test]
fn own_hosts_dedupe_and_unknown_names() {
    // S§7.5 own hosts, S§13 limit 2, one delivery per ULID
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(
        &m,
        &[("bob@b", folder(&m, "bob@b", &[u(1)])), ("bob@b2", folder(&m, "bob@b2", &[u(1), u(2)])), ("carol@b", folder(&m, "carol@b", &[u(3)]))],
    );
    let (res, lines) = go(&m, &sp, &t, &["b", "b2"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![(KEY.into(), u(1)), (KEY.into(), u(2))], acked: vec![u(1), u(2)], left: 0 }));
    assert!(lines.is_empty());
    assert_eq!(names(&new_dir(&sp)), [file(u(1)), file(u(2))]);
}

#[test]
fn own_ack_entries_are_not_candidates() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::from([u(1)]), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported::default()));
    assert!(!sp.mail.join(KEY).exists());
}

#[test]
fn a_passed_deadline_or_a_bad_target_reads_nothing() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    let mut lines = Vec::new();
    let res = run(
        &sp,
        &Store::open(&m.paths, WS_ID),
        &m.wt,
        &t,
        &["b".into()],
        &bob(),
        &BTreeSet::new(),
        &mut BTreeSet::new(),
        5000,
        Instant::now(),
        &NoSeam,
        &mut |l| lines.push(l.to_string()),
    );
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }));
    assert!(lines.is_empty(), "{lines:?}"); // stopping at the deadline is normal: no error line
    for (targets, host) in [
        (vec![Target { name: "bob".into(), pane_key: "../x".into() }], "b"),
        (vec![Target { name: "cli".into(), pane_key: KEY.into() }], "b"),
        (bob(), "B!"),
    ] {
        let res = run(
            &sp,
            &Store::open(&m.paths, WS_ID),
            &m.wt,
            &t,
            &[host.into()],
            &targets,
            &BTreeSet::new(),
            &mut BTreeSet::new(),
            5000,
            far(),
            &NoSeam,
            &mut |_| {},
        );
        assert_eq!(res, Ok(Imported::default()));
    }
    assert!(!sp.mail.join(KEY).exists() && !sp.incoming.exists());
}

// Round 2, fix 1: the json check refuses what the maildir reader refuses.
#[test]
fn check_message_refuses_values_the_reader_refuses() {
    let m = msg(u(1), "bob@b");
    for extra in [&br#""x":1e400,"#[..], br#""x":"\ud800","#, b"\"x\":\"\xff\","] {
        let mut b = b"{".to_vec();
        b.extend_from_slice(extra);
        b.extend_from_slice(&m[1..]);
        // The json check refuses exactly what the reader refuses. This build of serde_json has `arbitrary_precision`
        // (from zygo-proxy), so the reader keeps `1e400` as its digits and accepts it; the other two it refuses.
        let reader = serde_json::from_slice::<zygo_workspace::mail::Message>(&b).is_ok();
        assert_eq!(check(u(1), &b).is_ok(), reader, "{:?}", String::from_utf8_lossy(&b));
        if extra != br#""x":1e400,"# {
            assert_eq!(check(u(1), &b), Err("json"), "{:?}", String::from_utf8_lossy(&b));
        }
    }
}

#[test]
fn a_delivered_message_reads_back_through_the_store() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let b = odd(u(1));
    let f = tree_literally(&m.root, &[("100644", file(u(1)).as_bytes(), &blob(&m.root, &b))]);
    let t = tip(&m, &[("bob@b", f)]);
    assert_eq!(go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam).0.unwrap().delivered, [(KEY.to_string(), u(1))]);
    let got = zygo_workspace::mail::store::read(&sp.mail, KEY, 10).unwrap();
    assert_eq!(got.len(), 1);
    let g = &got[0];
    assert_eq!(
        (g.version, g.id.as_str(), g.from.as_str(), g.to.as_str(), g.sent_at.as_str(), g.subject.as_str(), g.body.as_str()),
        (1, u(1).to_string().as_str(), "alice@a", "bob@b", "2026-11-25T10:00:00Z", "s", "b")
    );
    assert_eq!(g.extra.get("x-extra"), Some(&serde_json::json!([1, {"k": null}])));
}

// Round 2, fix 2: a staged file torn by a crash during its write is deleted and imported again.
#[test]
fn finish_incoming_deletes_a_torn_staged_file() {
    let full = msg(u(1), "bob@b");
    for torn in [Vec::new(), full[..full.len() / 2].to_vec()] {
        let r = Remote::new();
        let m = Machine::new(&r);
        let sp = sync_paths(&m);
        let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
        for d in [&sp.mail, &sp.sync, &sp.incoming] {
            zygo_workspace::mail::ensure_mail_root(d).unwrap();
        }
        staged(&sp, &format!("{KEY}.{}.json", u(1)), &torn);
        assert!(finish_incoming(&sp, &Store::open(&m.paths, WS_ID)).unwrap().is_empty(), "{}", torn.len());
        assert_eq!(names(&sp.incoming), Vec::<String>::new());
        assert!(!imported_load(&sp).unwrap().contains(&u(1)));
        assert!(!new_dir(&sp).exists());
        let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
        assert_eq!(res, Ok(Imported { read: None, delivered: vec![(KEY.into(), u(1))], acked: vec![u(1)], left: 0 }));
        assert!(lines.is_empty());
        assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
        assert_eq!(fs::read(new_dir(&sp).join(file(u(1)))).unwrap(), full);
    }
}

// Round 2, fix 3: one full inbox with a backlog does not stop import for the other members.
#[test]
fn a_full_inbox_with_a_backlog_does_not_stop_the_others() {
    const CAROL: &str = "kcccccccc";
    let targets = vec![Target { name: "bob".into(), pane_key: KEY.into() }, Target { name: "carol".into(), pane_key: CAROL.into() }];
    // bob's inbox room (max_unread 3) and the bob messages then delivered
    for (bob_unread, bob_got) in [(3u64, 0u64), (2, 1)] {
        let r = Remote::new();
        let m = Machine::new(&r);
        let sp = sync_paths(&m);
        let ids: Vec<Ulid> = (1..=CANDIDATE_CAP as u64 + 1).map(u).collect();
        let bs = blobs(&m, &ids.iter().map(|id| msg(*id, "bob@b")).collect::<Vec<_>>());
        let fs_: Vec<String> = ids.iter().map(|id| file(*id)).collect();
        let e: Vec<(&str, &[u8], &str)> = fs_.iter().zip(&bs).map(|(n, b)| ("100644", n.as_bytes(), b.as_str())).collect();
        let carol: Vec<Ulid> = (1001..=1003).map(u).collect();
        let t = tip(&m, &[("bob@b", tree_literally(&m.root, &e)), ("carol@b", folder(&m, "carol@b", &carol))]);
        fs::create_dir_all(new_dir(&sp)).unwrap();
        for n in 0..bob_unread {
            fs::write(new_dir(&sp).join(file(u(9000 + n))), b"{}").unwrap();
        }
        let mut lines = Vec::new();
        let res = run(
            &sp,
            &Store::open(&m.paths, WS_ID),
            &m.wt,
            &t,
            &["b".into()],
            &targets,
            &BTreeSet::new(),
            &mut BTreeSet::new(),
            3,
            far(),
            &NoSeam,
            &mut |l| lines.push(l.to_string()),
        )
        .unwrap();
        let mut want: Vec<(String, Ulid)> = (1..=bob_got).map(|n| (KEY.to_string(), u(n))).collect();
        want.extend(carol.iter().map(|id| (CAROL.to_string(), *id)));
        assert_eq!(res.delivered, want, "bob room {}", 3 - bob_unread);
        assert!(res.left >= 1);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(names(&sp.mail.join(CAROL).join("new")).len(), 3);
    }
}

// Round 2, fix 4: a real ls-tree failure (not the deadline) is logged.
#[test]
fn a_failed_ls_tree_is_logged() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let (res, lines) = go(&m, &sp, missing, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }));
    assert_eq!(lines, ["mail sync: import: ls-tree"]);
}

// ---- FX-24: the import and the finish of incoming/ are M§5 deliveries (S§8.5 "Delivery, crash-safe", step 5) ----

/// Holds `mail/lock` of `sp` exclusive, as a removal of a maildir holds it (M§5 P1), until the file is dropped.
fn hold_mail_lock(sp: &SyncPaths) -> fs::File {
    use std::os::unix::fs::OpenOptionsExt;
    zygo_workspace::mail::ensure_mail_dir(&sp.mail).unwrap();
    let f = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(sp.mail.join("lock")).unwrap();
    fs4::FileExt::try_lock(&f).unwrap();
    f
}

#[test] // d3, author's call 2: a candidate whose key has no record in the read under the lock waits on the branch
fn import_to_a_key_with_no_record_stages_nothing() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    m.workspace(&[("kcccccccc", "carol")]); // bob's record went; bob() is the older read of the gate
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported::default()));
    assert!(lines.is_empty(), "{lines:?}");
    assert!(!sp.mail.join(KEY).exists() && !sp.incoming.exists());
    assert!(!imported_load(&sp).unwrap().contains(&u(1)));
    m.workspace(&[(KEY, "bob")]); // the message waited on the branch
    let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![(KEY.into(), u(1))], acked: vec![u(1)], left: 0 }));
}

#[test] // d3, author's calls 4 and 7: a mail/lock held for the whole bound stops the import for this pass
fn import_stops_at_a_held_mail_lock() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1), u(2)]))]);
    let held = hold_mail_lock(&sp);
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }));
    assert_eq!(lines, [log_line(u(1), "busy")]); // review F6: the error kind
    assert!(!sp.mail.join(KEY).exists() && !sp.incoming.exists());
    assert!(imported_load(&sp).unwrap().is_empty());
    drop(held);
    let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res.unwrap().delivered, [(KEY.to_string(), u(1)), (KEY.to_string(), u(2))]);
}

#[test] // FX-24 review F6: a delivery that cannot begin logs its error kind, not `lock`, and stops the import
fn import_logs_the_kind_of_a_delivery_that_cannot_begin() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1), u(2)]))]);
    let state = Store::open(&m.paths, WS_ID).dir().join("workspace.json");
    let good = fs::read(&state).unwrap();
    for (bytes, kind) in [(None, "no-workspace"), (Some(b"{".to_vec()), "state")] {
        match &bytes {
            None => fs::remove_file(&state).unwrap(),
            Some(b) => fs::write(&state, b).unwrap(),
        }
        let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
        assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }), "{kind}");
        assert_eq!(lines, [log_line(u(1), kind)]);
        assert!(!sp.mail.join(KEY).exists() && imported_load(&sp).unwrap().is_empty(), "{kind}");
        fs::write(&state, &good).unwrap();
    }
}

#[test] // d2, author's call 3: a staged file whose key has no record is deleted, the log unchanged, no maildir made
fn finish_incoming_deletes_a_staged_file_of_a_key_with_no_record() {
    for logged in [false, true] {
        let (_t, sp, store) = local(); // record: bob only
        staged(&sp, &format!("kcccccccc.{}.json", u(1)), &msg(u(1), "carol@b"));
        if logged {
            imported_append(&sp, u(1)).unwrap();
        }
        assert!(finish_incoming(&sp, &store).unwrap().is_empty(), "logged {logged}");
        assert_eq!(names(&sp.incoming), Vec::<String>::new(), "logged {logged}");
        assert!(!sp.mail.join("kcccccccc").exists(), "logged {logged}");
        assert_eq!(imported_load(&sp).unwrap().contains(&u(1)), logged, "logged {logged}");
    }
}

#[test] // d2, author's call 7: a mail/lock held for the whole bound ends the finish; the staged file stays
fn finish_incoming_stops_at_a_held_mail_lock() {
    let (_t, sp, store) = local();
    let name = format!("{KEY}.{}.json", u(1));
    staged(&sp, &name, &msg(u(1), "bob@b"));
    let held = hold_mail_lock(&sp);
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming), [name]);
    assert!(!new_dir(&sp).exists());
    assert!(imported_load(&sp).unwrap().is_empty());
    drop(held);
    assert_eq!(finish_incoming(&sp, &store).unwrap(), [(KEY.to_string(), u(1))]);
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
}

#[test] // FX-24 review F1: a record gone for a short time (up step 8 to its undo write) loses no logged staged message
fn a_short_record_gap_keeps_a_logged_staged_message() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    let store = Store::open(&m.paths, WS_ID);
    // the process stops between step 2 (log append) and step 3 (move into new/)
    assert_eq!(go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &CrashAt("after_log")).0, Err(Crash("after_log")));
    let staged = vec![format!("{KEY}.{}.json", u(1))];
    assert_eq!(names(&sp.incoming), staged);
    assert!(imported_load(&sp).unwrap().contains(&u(1)));
    assert!(fs::symlink_metadata(sp.mail.join(KEY)).is_ok_and(|m| m.is_dir()), "step 1 makes bob's maildir");
    // up step 8 wrote the state without bob's record; his maildir stays until the up write or the undo write (M§5)
    m.workspace(&[("kcccccccc", "carol")]);
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming), staged, "the staged file stays while bob's maildir exists");
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![], left: 1 }), "a logged ULID with a staged file waits");
    assert!(lines.is_empty(), "{lines:?}");
    // the undo write of up puts bob's record back: the next pass delivers to bob, then acknowledges
    m.workspace(&[(KEY, "bob"), ("kcccccccc", "carol")]);
    assert_eq!(finish_incoming(&sp, &store).unwrap(), [(KEY.to_string(), u(1))]);
    assert_eq!(names(&new_dir(&sp)), [file(u(1))]);
    assert_eq!(names(&sp.incoming), Vec::<String>::new());
    let (res, _) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(res, Ok(Imported { read: None, delivered: vec![], acked: vec![u(1)], left: 0 }));
}

#[test] // FX-24 review F2: the folder name maps to the key of the read under mail/lock, not of the pass's first read
fn import_delivers_by_the_name_to_key_map_under_the_lock() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    m.workspace(&[(KEY, "robert"), ("kcccccccc", "bob")]); // bob() is the older read: bob was KEY
    let (res, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    let res = res.unwrap();
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!((res.delivered, res.acked, res.left), (vec![("kcccccccc".to_string(), u(1))], vec![u(1)], 0));
    assert!(sp.mail.join("kcccccccc").join("new").join(file(u(1))).is_file());
    assert!(!new_dir(&sp).join(file(u(1))).exists(), "robert got bob's message");
}

#[test] // FX-24 review F1: no record and no maildir (M§5 removed it after the record went) is the only delete
fn finish_incoming_keeps_a_staged_file_while_its_maildir_exists() {
    let (_t, sp, store) = local(); // record: bob only
    let name = format!("kcccccccc.{}.json", u(1));
    staged(&sp, &name, &msg(u(1), "carol@b"));
    imported_append(&sp, u(1)).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.mail.join("kcccccccc")).unwrap();
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming), [name]);
    fs::remove_dir(sp.mail.join("kcccccccc")).unwrap(); // the M§5 removal after the up write
    assert!(finish_incoming(&sp, &store).unwrap().is_empty());
    assert_eq!(names(&sp.incoming), Vec::<String>::new());
    assert!(!sp.mail.join("kcccccccc").exists());
    assert!(imported_load(&sp).unwrap().contains(&u(1)));
}

#[test] // FX-24 review R2 F2, S§8.5: a link at mail/ is the kind `mail`, apart from `state`
fn mail_that_is_a_link_is_logged_as_mail() {
    let r = Remote::new();
    let m = Machine::new(&r);
    let sp = sync_paths(&m);
    let t = tip(&m, &[("bob@b", folder(&m, "bob@b", &[u(1)]))]);
    let _ = fs::remove_dir_all(&sp.mail);
    let elsewhere = m.root.parent().unwrap().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &sp.mail).unwrap();
    assert!(Store::open(&m.paths, WS_ID).read().unwrap().is_some(), "the state reads");
    let (_, lines) = go(&m, &sp, &t, &["b"], &BTreeSet::new(), 5000, &NoSeam);
    assert_eq!(lines, [log_line(u(1), "mail")]);
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "a delivery wrote through the link");
}
