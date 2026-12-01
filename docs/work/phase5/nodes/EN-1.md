# EN-1 — Enlistment base: `live_direct`, the sweep as a function, and the tests of E§11 steps 1 to 3

**Spec:** docs/specs/2026-11-30-auto-enlistment-design.md E§11 steps 1, 2 and 3, E§5.2, E§5.3, E§5.6, E§6; acceptance items 3, 8, 12 of E§13; roadmap row P5-40 (the part that pull request #324 did not build)
**Files:** `crates/zygo-workspace/src/state.rs`, `crates/zygo-workspace/src/enlist.rs`, `crates/zygo-workspace/tests/state.rs`, `crates/zygo-workspace/tests/enlist.rs`, `crates/zygo-core/src/session_view.rs`, `docs/specs/2026-11-30-auto-enlistment-design.md` (one change-log line: which function names of E§11 step 3 the code has)
**Consumes:** —
**Produces:** `zygo_workspace::state::Store::live_direct(&self, ws: &Workspace) -> Vec<String>` (the keys of the direct records whose launcher is live, in key order), `zygo_workspace::enlist::sweep(store: &Store, sessions_dir: &Path, keep: Duration, now: u64, bound: Duration) -> Vec<String>` (E§5.6; the removed keys; `join` calls it)
**Acceptance:** `cargo test -p zygo-workspace -p zygo-core --locked enlist_` → tests named `enlist_…` run in each of the two crates (0 tests in a crate is a fail) and all pass; each test name of E§11 steps 1, 2 and 3 exists (22 names: 4, 3 and 15) and runs with no `--ignored`; a test of today with the same behavior under another name gets the name of E§11; the bound of the wait for `lock` is 5 s (E§5.2), by a constant that a test reads
**Premises:** the structure of `main` (pull request #324: the name choice and the new state are inside `enlist::join`, not the functions `choose` and `new_state` of E§11 step 3): the 15 tests of step 3 can state their behavior through `join` → `join` stays, and this node records the names in the change log of the spec; a test of step 3 cannot state its behavior through `join` → this node makes the function of E§11 step 3 that the test needs, with the signature of E§11

## Plan

Parent: 59b99282c20ec6d2ab457857c8e75733660d433f

(`git merge-base HEAD origin/phase-5`; compute it again after each merge into the node branch.)

### State of the code (pull request #324)

- Built, and not changed here: `Workspace.auto_enlisted`, `MemberRecord.direct`, `MemberRecord.name_derived` (`crates/zygo-workspace/src/state.rs:62-63, 162-167`); `Store::live_launcher` passes over a direct record (`state.rs:741-759`); `Member.direct` (`crates/zygo-core/src/session_view.rs:173-174`); `member_slug`, `name_candidates`, `join`, `leave` (`crates/zygo-workspace/src/enlist.rs`).
- Not built: `Store::live_direct`; `enlist::sweep` (the sweep is lines 174-187 inside the write of `join`); a 5 s bound for `lock` (`enlist::WAIT` is 2 s and `join` uses it for `lock` too, `enlist.rs:33, 163`).
- Premise outcome: each of the 15 tests of E§11 step 3 states its behavior through `join` or through `sweep`. So `join` stays, this node makes no `choose` and no `new_state`, and step 15 records that in the change log of the spec.
- 12 `enlist_` tests are in `crates/zygo-workspace/tests/enlist.rs` today. 6 get a name of E§11 (Task 3). No `enlist_` test is in `tests/state.rs` or in `zygo-core`.

### Consumes

The contract has none. The code that the steps call, as it is now:

- `Store::open(paths: &Paths, ws_id: &str) -> Store`; `Store::dir(&self) -> &Path`; `Store::read(&self) -> Result<Option<Workspace>, StateError>`
- `Store::update(&self, bound: Duration, f: &mut dyn FnMut(&mut Workspace) -> anyhow::Result<()>) -> Result<Workspace, StateError>`
- `Store::update_existing(&self, bound: Duration, f: &mut dyn FnMut(&mut Workspace) -> anyhow::Result<()>) -> Result<Option<Workspace>, StateError>` (`Ok(None)`: no state; it makes nothing)
- `Store::live_launcher(&self, ws: &Workspace) -> Option<String>`; `Store::live_member(&self, ws: &Workspace) -> Option<String>`; `Store::live_session(&self, m: &MemberRecord) -> Option<PathBuf>`; private `Store::live_key(&self, ws: &Workspace, direct: bool) -> Option<String>`
- `crate::mail::with_exclusive<T>(store: &Store, bound: Duration, f: impl FnOnce(bool) -> T) -> T` (`f(true)`: `mail/lock` is held, or `mail/` does not exist)
- `crate::mail::remove_maildir_held(store: &Store, key: &str) -> std::io::Result<bool>`
- `crate::mail::store::drop_unread_older(mail_dir: &Path, key: &str, keep: Duration, now: SystemTime) -> Result<usize, MailError>`; `crate::mail::store::unread(mail_dir: &Path, key: &str) -> Result<usize, MailError>` (`Ok(0)` for a maildir that does not exist)
- `crate::mail::mail_dir(paths: &Paths, ws_id: &str) -> PathBuf` is `Store::dir().join("mail")`
- `enlist::join(paths: &Paths, top: &Path, common_dir: &Path, session: &str, kind: Agent, name: Option<&str>, git_bound: Duration, keep: Duration) -> Result<Enlisted, JoinError>` (the signature does not change)

### Produces

- `zygo_workspace::state::Store::live_direct(&self, ws: &Workspace) -> Vec<String>`: the keys of the direct records whose launcher is live, in key order.
- `zygo_workspace::enlist::sweep(store: &Store, sessions_dir: &Path, keep: Duration, now: u64, bound: Duration) -> Vec<String>`: E§5.6; the removed keys; `join` calls it. `now` is unix seconds.
- `zygo_workspace::enlist::LOCK_WAIT: Duration` = 5 s (new; the constant that the Acceptance names). `enlist::WAIT` stays 2 s (`crates/zygo/src/cmd/mail.rs:474` uses it).
- `zygo_workspace::enlist::join_within(paths: &Paths, top: &Path, common_dir: &Path, session: &str, kind: Agent, name: Option<&str>, git_bound: Duration, keep: Duration, mail_wait: Duration) -> Result<Enlisted, JoinError>` (new): `join` with the bound of `mail/lock` given. `join` is `join_within(…, WAIT)`. It exists because the bound of `mail/lock` in `join` is fixed, and a test that holds `mail/lock` must not wait on the wall clock: the guard test gives a zero bound.

Lead decision (2026-12-01): `join` changes no behavior. It keeps `mail/lock` and `lock` and its one write, and a stale record gives its key only when the sweep ran under `mail/lock` (the guard of pull request #324, `enlist.rs:98-106`). "`join` calls it" means one copy of the sweep rule: a private core that `sweep` and `join` both call, each inside its own locks.

### Task 1: the view marker (E§11 step 2)

- [x] 1. In `crates/zygo-core/src/session_view.rs`, add at the end of the file (the file has no test module today, and it is the one `zygo-core` file of the contract):

```rust
#[cfg(test)]
mod tests {
    use super::Member;
    use serde_json::json;

    const WS: &str = "0123456789abcdef";
    const KEY: &str = "kabcdefgh";

    #[test] // E§6: absent means false
    fn enlist_marker_direct_defaults_false() {
        let m: Member = serde_json::from_value(json!({"ws_id": WS, "pane": KEY})).unwrap();
        assert!(!m.direct);
        assert_eq!(m, Member { ws_id: WS.into(), pane: KEY.into(), ..Member::default() });
    }

    #[test]
    fn enlist_marker_direct_round_trips() {
        let m = Member { ws_id: WS.into(), pane: KEY.into(), name: Some("phase-5".into()), direct: true, ..Member::default() };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v, json!({"ws_id": WS, "pane": KEY, "name": "phase-5", "direct": true}));
        assert_eq!(serde_json::from_value::<Member>(v).unwrap(), m);
    }

    #[test] // a pane member: the bytes are those of a view before the field existed
    fn enlist_marker_without_direct_is_written_as_before() {
        let m = Member { ws_id: WS.into(), pane: KEY.into(), name: Some("lead".into()), ..Member::default() };
        assert_eq!(serde_json::to_string(&m).unwrap(), r#"{"ws_id":"0123456789abcdef","pane":"kabcdefgh","name":"lead"}"#);
    }
}
```

- [x] 2. Run `cargo test -p zygo-core --locked enlist_`. Result: 3 passed. They pass with no code change, because pull request #324 built the field. A test that fails is a finding: stop and report it; do not change the assertion.
- [x] 3. Commit: `test(core): the enlist_marker tests of E§11 step 2`.

### Task 2: the state fields and `live_direct` (E§11 step 1)

All tests go in `crates/zygo-workspace/tests/state.rs`, after `live_launcher_reads_committed_and_pending_sessions`. They use the helpers of that file: `paths`, `identity`, `doc`, `put`, `raw`, `hold`, `ID`, `KEY`, `S5`.

- [x] 4. Add these three tests and the two helpers:

```rust
#[test] // E§6: a file of an older zygo has none of the three fields
fn enlist_state_fields_default_false_in_an_old_file() {
    let t = TempDir::new().unwrap();
    let store = Store::open(&paths(t.path()), ID);
    let mut v = doc();
    v["members"] = json!({KEY: {"state": "running", "launch": {"kind": "claude-code"}}});
    put(&store, &v);
    let ws = store.read().unwrap().unwrap();
    assert!(!ws.auto_enlisted);
    assert!(!ws.members[KEY].direct && !ws.members[KEY].name_derived);
}

#[test] // E§6: `false` is not written; `true` is written and read back
fn enlist_state_fields_round_trip_and_are_absent_when_false() {
    let t = TempDir::new().unwrap();
    let store = Store::open(&paths(t.path()), ID);
    store
        .update(S5, &mut |ws| {
            identity(ws)?;
            ws.members.insert(KEY.into(), MemberRecord::new("claude-code".parse::<Agent>().unwrap()));
            Ok(())
        })
        .unwrap();
    let v: Value = serde_json::from_slice(&raw(&store)).unwrap();
    assert!(v.get("auto_enlisted").is_none());
    assert!(v["members"][KEY].get("direct").is_none() && v["members"][KEY].get("name_derived").is_none());
    let written = store
        .update(S5, &mut |ws| {
            ws.auto_enlisted = true;
            let m = ws.members.get_mut(KEY).unwrap();
            m.direct = true;
            m.name_derived = true;
            Ok(())
        })
        .unwrap();
    let v: Value = serde_json::from_slice(&raw(&store)).unwrap();
    assert_eq!((&v["auto_enlisted"], &v["members"][KEY]["direct"], &v["members"][KEY]["name_derived"]), (&json!(true), &json!(true), &json!(true)));
    let read = store.read().unwrap().unwrap();
    assert_eq!(read, written);
    assert!(read.auto_enlisted && read.members[KEY].direct && read.members[KEY].name_derived);
}

/// `<sessions_dir>/<id>` with `token`; live (a held `pid` lock, as long as the result lives) when `live`.
#[cfg(unix)]
fn enlist_session(p: &Paths, id: &str, live: bool) -> Option<fs::File> {
    let dir = p.sessions_dir.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("token"), "t").unwrap();
    let pid = hold(dir.join("pid"));
    live.then_some(pid)
}

#[cfg(unix)]
fn enlist_record(committed: Option<&str>, pending: Option<&str>, direct: bool) -> MemberRecord {
    let mut m = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    m.zygo_session = committed.map(String::from);
    m.pending = pending.map(|s| Pending { zygo_session: s.into(), ..Default::default() });
    m.direct = direct;
    m
}

#[cfg(unix)]
#[test] // E§11 step 1: a live direct record is not a live pane launcher
fn enlist_live_launcher_skips_direct_records() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = Store::open(&p, ID);
    let _live = enlist_session(&p, "01LIVE", true);
    let mut ws = Workspace::new(ID);
    ws.members.insert("kaaaaaaaa".into(), enlist_record(Some("01LIVE"), None, true));
    assert_eq!(store.live_launcher(&ws), None);
    assert_eq!(store.live_member(&ws), Some("kaaaaaaaa".into()));
    // a live pane record after it in key order is the answer
    ws.members.insert("kbbbbbbbb".into(), enlist_record(None, Some("01LIVE"), false));
    assert_eq!(store.live_launcher(&ws), Some("kbbbbbbbb".into()));
}
```

- [x] 5. Run `cargo test -p zygo-workspace --locked --test state enlist_`. Result: 3 passed, with no code change (pull request #324 built the fields and the rule). A test that fails is a finding: stop and report.
- [x] 6. Add the failing test:

```rust
#[cfg(unix)]
#[test] // E§11 step 1: the keys of the direct records whose launcher is live, in key order
fn enlist_live_direct_lists_live_direct_records() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = Store::open(&p, ID);
    let _live = enlist_session(&p, "01LIVE", true);
    enlist_session(&p, "01DEAD", false);
    let mut ws = Workspace::new(ID);
    assert!(store.live_direct(&ws).is_empty());
    ws.members.insert("kddddddda".into(), enlist_record(Some("01LIVE"), None, true)); // committed, live
    ws.members.insert("kaaaaaaaa".into(), enlist_record(Some("01DEAD"), Some("01LIVE"), true)); // pending, live
    ws.members.insert("kbbbbbbbb".into(), enlist_record(Some("01DEAD"), None, true)); // direct, not live
    ws.members.insert("kccccccca".into(), enlist_record(Some("01LIVE"), None, false)); // a pane member, live
    assert_eq!(store.live_direct(&ws), ["kaaaaaaaa", "kddddddda"]);
    // a store whose id is not valid looks up nothing, as `live_launcher`
    assert!(Store::open(&p, "..").live_direct(&ws).is_empty());
}
```

- [x] 7. Run `cargo test -p zygo-workspace --locked --test state enlist_live_direct`. Result: it does not compile: no method `live_direct`.
- [x] 8. In `crates/zygo-workspace/src/state.rs`, in `impl Store` after `live_member`, add `pub fn live_direct(&self, ws: &Workspace) -> Vec<String>`. The live rule of one record is the rule that `live_key` has now (the committed or the pending session id passes `valid_session_id` and `session_dir::live`; a store id that is not valid gives nothing). Move that rule to one private function that `live_key` and `live_direct` both call; do not write it twice. `live_launcher` and `live_member` keep their results.
- [x] 9. Run `cargo test -p zygo-workspace --locked --test state`. Result: 0 failed; the 4 `enlist_` tests and `live_launcher_reads_committed_and_pending_sessions` pass.
- [x] 10. Commit: `feat(workspace): Store::live_direct and the enlist_ state tests of E§11 step 1`.

### Task 3: the names of E§11 step 3 for the tests of `join`

File: `crates/zygo-workspace/tests/enlist.rs`. No production change in this task.

- [x] 11. Rename these 6 tests. Keep each body, except as the table says.

| Name today | Name of E§11 | Body change |
|---|---|---|
| `enlist_join_creates_the_state_and_a_direct_member` | `enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check` | Add after `assert!(ws.auto_enlisted);`: `assert_eq!((ws.version, ws.id.as_str(), ws.loadout.as_str()), (zygo_workspace::state::VERSION, e.ws_id.as_str(), ""));` and `assert_ne!(ws.phase_since, 0);`. (`Store::read` runs the AU84 check, so the read is the read check.) |
| `enlist_two_sessions_in_one_folder_have_different_names` | `enlist_choose_passes_over_a_live_direct_name` | None. |
| `enlist_an_explicit_name_is_taken_or_refused` | `enlist_choose_refuses_a_held_explicit_name` | None. |
| `enlist_a_stale_record_of_a_dead_session_goes_at_the_next_join` | `enlist_sweep_removes_a_stale_record_with_no_unread_mail` | None. |
| `enlist_a_stale_record_with_unread_mail_stays_ended` | `enlist_sweep_keeps_a_stale_record_with_unread_mail_as_ended` | None. |
| `enlist_derived_names_are_valid_member_names` | `enlist_slug_table` | Add the 5 rows of E§11 at the top (below). Move the last 5 lines (from `// The main checkout of a repository whose folder is` to the `zygo-2` assert) to the new test `enlist_choose_passes_over_a_reserved_name`. |

The 5 rows of `enlist_slug_table`:

```rust
    assert_eq!(member_slug("Phase-5"), "phase-5");
    assert_eq!(member_slug("my repo"), "my-repo");
    assert_eq!(member_slug("2026-plan"), "w-2026-plan");
    assert_eq!(member_slug("---"), "session");
    // 40 characters; character 32 is `-`: cut to 32, then no `-` at the end
    assert_eq!(member_slug(&format!("{}-{}", "a".repeat(31), "b".repeat(8))), "a".repeat(31));
```

- [x] 12. Add these 6 tests and their helper (the first test holds the 5 moved lines):

```rust
#[test] // E§5.3, M§6: `zygo` is reserved, so the main checkout `zygo` gives `zygo-2`
fn enlist_choose_passes_over_a_reserved_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "zygo");
    let _live = live_session(&p, SID);
    assert_eq!(join(&p, &root, SID).name.as_deref(), Some("zygo-2"));
}

#[test] // E§5.3: a candidate that no record has: the name, with a new key
fn enlist_choose_takes_the_free_base() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let _live = live_session(&p, SID);
    let e = join(&p, &root, SID);
    assert_eq!(e.name.as_deref(), Some("app"));
    assert!(valid_pane_key(&e.key), "{}", e.key);
    let ws = Store::open(&p, &e.ws_id).read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&e.key];
    assert_eq!((m.name.as_deref(), m.name_derived, m.direct), (Some("app"), true, true));
}

#[test] // E§5.3 "Held": the name of a pane, and the name of a pane member record whose launcher is not live
fn enlist_choose_passes_over_a_pane_member_name() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    Store::open(&p, &a.ws_id)
        .update(S5, &mut |ws| {
            ws.panes.push(Pane { key: PANE.into(), kind: PaneKind::Agent(agent()), name: Some("app".into()), ..Pane::default() });
            let mut m = MemberRecord::new(agent());
            m.name = Some("app-2".into());
            ws.members.insert("kaaaaaaab".into(), m);
            Ok(())
        })
        .unwrap();
    assert_eq!(join(&p, &root, SID2).name.as_deref(), Some("app-3"));
}

/// A stale direct record with one unread message (so the sweep keeps it) and a field of its old session; then a new
/// session with the same name. `name`: the `--name` of both launches.
fn takes_a_stale_record(name: Option<&str>, expect: &str, derived: bool) {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let a = try_join(&p, &root, SID, name).unwrap(); // no session folder: the launcher is not live
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, expect, "kept");
    store
        .update(S5, &mut |ws| {
            ws.members.get_mut(&a.key).unwrap().agent_session = Some("old".into());
            Ok(())
        })
        .unwrap();
    let _live = live_session(&p, SID2);
    let b = try_join(&p, &root, SID2, name).unwrap();
    assert_eq!((b.key.as_str(), b.name.as_deref()), (a.key.as_str(), Some(expect)));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 1);
    let m = &ws.members[&b.key];
    // The record is new: no field of the old session stays.
    assert_eq!((m.state, m.zygo_session.as_deref(), m.agent_session.as_deref()), (MemberState::Running, Some(SID2), None));
    assert_eq!((m.direct, m.name_derived, m.name.as_deref()), (true, derived, Some(expect)));
    assert_eq!(mail_store::unread(&mail_dir(&p, &a.ws_id), &b.key).unwrap(), 1); // the mailbox goes with the key
}

#[test] // E§5.3: a candidate that a stale record has: the name and the key of that record
fn enlist_choose_takes_the_key_of_a_stale_record() {
    takes_a_stale_record(None, "app", true);
}

#[test] // E§5.3: `--name` with a name that a stale record has is not held
fn enlist_choose_explicit_name_takes_a_stale_record() {
    takes_a_stale_record(Some("elena"), "elena", false);
}

#[test] // E§5.3: the base and `-2` to `-99` are all held: the member has no name
fn enlist_choose_gives_no_name_after_99() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let (_l1, _l2) = (live_session(&p, SID), live_session(&p, SID2));
    let a = try_join(&p, &root, SID, Some("seed")).unwrap();
    let store = Store::open(&p, &a.ws_id);
    store
        .update(S5, &mut |ws| {
            for (i, n) in name_candidates("app").into_iter().enumerate() {
                let mut m = MemberRecord::new(agent()); // a pane member record
                m.name = Some(n);
                ws.members.insert(format!("kaaaaaa{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char), m);
            }
            Ok(())
        })
        .unwrap();
    let b = join(&p, &root, SID2);
    assert_eq!(b.name, None);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 101);
    let m = &ws.members[&b.key];
    assert_eq!((m.name.as_deref(), m.name_derived, m.direct), (None, false, true));
}
```

- [x] 13. Run `cargo test -p zygo-workspace --locked --test enlist`. Result: 18 passed, 0 failed, with no production change (the behavior is of pull request #324). A test that fails is a finding: stop and report it with the output; do not change an assertion and do not change `join` to make it pass.
- [x] 14. Commit: `test(workspace): the test names of E§11 step 3 for the name choice and the new state`.
- [x] 15. In `docs/specs/2026-11-30-auto-enlistment-design.md`, add one row at the end of the "Change log" table. It goes into the commit of step 22, because it names `sweep`, which Task 4 makes.

```
| 2026-12-01 | 11 step 3 | lead (work graph phase5, node EN-1) | The code has `member_slug`, `name_candidates` and `sweep`. It has no `choose` and no `new_state`: the name choice and the new state are inside `enlist::join` (pull request #324). The 15 tests of step 3 keep their names and state their behavior through `join` and `sweep`. |
```

### Task 4: the 5 s bound of `lock`, and the sweep as a function (E§5.2, E§5.6)

- [x] 16. In `enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check`, add as the first line of the body (E§5.2: the bound of `lock`; E§5.6: the bound of `mail/lock`):

```rust
    assert_eq!((enlist::LOCK_WAIT, enlist::WAIT), (Duration::from_secs(5), Duration::from_secs(2)));
```

- [x] 17. Add to `crates/zygo-workspace/tests/enlist.rs` the helpers, the 3 tests of `sweep` and the guard test of `join`. No wall clock: the time of each message and `now` are given, and each call that meets a held `mail/lock` has a zero bound. The guard test is an added test, not one of the 22 names:

```rust
#[test] // the guard of `join`: with `mail/lock` not taken there is no sweep, and no stale record gives its key
fn enlist_join_does_not_take_a_stale_key_while_mail_lock_is_held() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let root = repo(&t.path().join("src"), "app");
    let a = join(&p, &root, SID); // no session folder: the launcher is not live
    let store = Store::open(&p, &a.ws_id);
    send(&p, &store, None, "app", "kept");
    let before = store.read().unwrap().unwrap().members[&a.key].clone();
    let lock = fs::OpenOptions::new().read(true).write(true).open(store.dir().join("mail/lock")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    let (_l2, _l3) = (live_session(&p, SID2), live_session(&p, SID3));
    let co = checkout(&root, std::time::Instant::now() + S5).unwrap();
    // The bound of `mail/lock` is zero, so the join does not wait for the held lock.
    let b = enlist::join_within(&p, &co.top, &co.common_dir, SID2, agent(), None, S5, KEEP, Duration::ZERO).unwrap();
    assert_ne!(b.key, a.key);
    assert_eq!(b.name.as_deref(), Some("app-2"));
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.len(), 2);
    assert_eq!(ws.members[&a.key], before); // no sweep: the stale record is as it was
    // `--name` with the name of the stale record is refused, as today.
    assert!(matches!(enlist::join_within(&p, &co.top, &co.common_dir, SID3, agent(), Some("app"), S5, KEEP, Duration::ZERO), Err(JoinError::NameHeld(_))));
    drop(lock);
    // With `mail/lock` free, the next join takes the key and the name of the stale record.
    let c = join(&p, &root, SID3);
    assert_eq!((c.key.as_str(), c.name.as_deref()), (a.key.as_str(), Some("app")));
}
```

The helpers and the 3 tests of `sweep` (no git):

```rust
const WS: &str = "0123456789abcdef";
/// Unix seconds: the time of the oldest message of the sweep tests.
const T0: u64 = 1_700_000_000;

/// A state `app` (phase `down`, no pane) with these member records.
fn state(p: &Paths, members: &[(&str, MemberRecord)]) -> Store {
    let store = Store::open(p, WS);
    store
        .update(S5, &mut |ws| {
            ws.name = "app".into();
            ws.tmux_session = "zygo-app".into();
            ws.members = members.iter().map(|(k, m)| (k.to_string(), m.clone())).collect();
            Ok(())
        })
        .unwrap();
    store
}

/// The record of a direct member `name` of the zygo session `session`, state `running`.
fn direct(session: &str, name: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent());
    m.direct = true;
    m.state = MemberState::Running;
    m.zygo_session = Some(session.into());
    m.name = Some(name.into());
    m
}

/// One message to `to`, sent at the unix second `at`.
fn post(p: &Paths, store: &Store, to: &str, at: u64) {
    let ws = store.read().unwrap().unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(at);
    let r = mail::send(p, &ws, None, to, "s", "the body", &zygo_config::MailConfig::default(), at).unwrap();
    assert_eq!((r.sent.len(), r.refused.len()), (1, 0));
}

#[test] // E§5.6: "older than keep" is by the time of the file name; a record with no maildir has no unread mail
fn enlist_sweep_removes_a_stale_record_whose_unread_mail_is_older_than_keep() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    // No session folder: each launcher is not live.
    let store = state(&p, &[("kaaaaaaab", direct(SID, "old")), ("kaaaaaaac", direct(SID2, "edge")), ("kaaaaaaad", direct(SID3, "none"))]);
    post(&p, &store, "old", T0); // age at the sweep: keep + 1 s
    post(&p, &store, "edge", T0 + 1); // age at the sweep: keep, which is not older
    let md = mail_dir(&p, WS);
    let now = T0 + KEEP.as_secs() + 1;
    assert_eq!(enlist::sweep(&store, &p.sessions_dir, KEEP, now, S5), ["kaaaaaaab", "kaaaaaaad"]);
    let ws = store.read().unwrap().unwrap();
    assert_eq!(ws.members.keys().map(String::as_str).collect::<Vec<_>>(), ["kaaaaaaac"]);
    assert_eq!(ws.members["kaaaaaaac"].state, MemberState::Ended);
    assert!(!md.join("kaaaaaaab").exists());
    assert_eq!(mail_store::unread(&md, "kaaaaaaac").unwrap(), 1);
    // A second sweep at the same time removes nothing.
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, now, S5).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), ws);
}

#[test] // E§5.6: never a pane member record, never a record whose launcher is live; no state: nothing is made
fn enlist_sweep_does_not_change_pane_members_or_live_direct_members() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let _live = live_session(&p, SID);
    let mut pane = MemberRecord::new(agent()); // a pane member record, launcher not live, no mail
    pane.state = MemberState::Resumable;
    pane.zygo_session = Some(SID2.into());
    pane.name = Some("lead".into());
    let store = state(&p, &[(PANE, pane), ("kaaaaaaab", direct(SID, "app"))]);
    let before = store.read().unwrap().unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, S5).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), before);
    let none = Store::open(&p, "fedcba9876543210");
    assert!(enlist::sweep(&none, &p.sessions_dir, KEEP, T0, S5).is_empty());
    assert!(!none.dir().exists());
}

#[test] // E§5.6: a `mail/lock` that is not taken skips the sweep. The bound is zero, so the test waits for nothing.
fn enlist_sweep_does_nothing_while_mail_lock_is_held() {
    let t = TempDir::new().unwrap();
    let p = paths(t.path());
    let store = state(&p, &[("kaaaaaaab", direct(SID, "app"))]); // not live, no mail
    let before = store.read().unwrap().unwrap();
    fs::create_dir_all(store.dir().join("mail")).unwrap();
    let lock = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(store.dir().join("mail/lock")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    assert!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, Duration::ZERO).is_empty());
    assert_eq!(store.read().unwrap().unwrap(), before);
    drop(lock);
    assert_eq!(enlist::sweep(&store, &p.sessions_dir, KEEP, T0, Duration::ZERO), ["kaaaaaaab"]);
    assert!(store.read().unwrap().unwrap().members.is_empty());
}
```

- [x] 18. Run `cargo test -p zygo-workspace --locked --test enlist enlist_`. Result: it does not compile: no `LOCK_WAIT`, no `sweep` and no `join_within` in `enlist`.
- [x] 19. In `crates/zygo-workspace/src/enlist.rs`:
  - Add `pub const LOCK_WAIT: Duration = Duration::from_secs(5);` with the doc line "The wait for `lock` of the join write (E§5.2: 5 s, as for launchers)." Change the doc line of `WAIT` to: "The wait for `mail/lock` held exclusive (E§5.5, E§5.6), and for `lock` of the leave write." `WAIT` stays 2 s.
  - Add the private core and `sweep`. The core is the block of `join` at lines 174-187; it takes no lock:

```rust
/// The sweep rule (E§5.6) on `ws`, for a caller that holds `mail/lock` exclusive and `lock`. A stale record is the
/// record of a direct member whose launcher is not live. The unread messages of a stale record that are older than
/// `keep` at `at` (the ULID time of the file name, no file is opened) are deleted; then a stale record with no unread
/// mail is removed from `ws`, and each other stale record is set to `ended`. A pane member record and a record whose
/// launcher is live do not change. Returns the removed keys, in key order: the caller removes their maildirs
/// (`remove_maildir_held`) after its write.
fn sweep_held(store: &Store, ws: &mut Workspace, keep: Duration, at: SystemTime) -> Vec<String> {
    let mail = store.dir().join("mail");
    let live = store.live_direct(ws);
    let stale: Vec<String> = ws.members.iter().filter(|(k, m)| m.direct && !live.contains(*k)).map(|(k, _)| k.clone()).collect();
    let mut gone = Vec::new();
    for k in stale {
        let _ = mail_store::drop_unread_older(&mail, &k, keep, at);
        // An error of the read counts as mail, so nothing is removed.
        if matches!(mail_store::unread(&mail, &k), Ok(0)) {
            ws.members.remove(&k);
            gone.push(k);
        } else if let Some(m) = ws.members.get_mut(&k) {
            m.state = MemberState::Ended;
        }
    }
    gone
}

/// The sweep of stale records (E§5.6; the rule: `sweep_held`), under `mail/lock` held exclusive and then `lock` (each
/// at most `bound`), at `now` (unix seconds). Returns the removed keys, in key order; their maildirs are removed after
/// the write. With `mail/lock` not taken, with `lock` not taken, or with no state, it changes nothing and returns none.
/// `Store` holds the sessions directory of its `Paths`, so `sessions_dir` is not read (the signature is of E§11).
pub fn sweep(store: &Store, _sessions_dir: &Path, keep: Duration, now: u64, bound: Duration) -> Vec<String> {
    with_exclusive(store, bound, |mail_held| {
        if !mail_held {
            return Vec::new();
        }
        let at = UNIX_EPOCH + Duration::from_secs(now);
        let mut gone: Vec<String> = Vec::new();
        let written = store.update_existing(bound, &mut |ws| {
            gone = sweep_held(store, ws, keep, at);
            Ok(())
        });
        if !matches!(written, Ok(Some(_))) {
            return Vec::new();
        }
        for k in &gone {
            let _ = remove_maildir_held(store, k);
        }
        gone
    })
}
```

  - Add `pub fn join_within` with the signature of "Produces": it is the body of `join` of today with three changes: (a) `with_exclusive(&store, mail_wait, …)` in place of `with_exclusive(&store, WAIT, …)`; (b) the write is `store.update(LOCK_WAIT, …)`; (c) the `if mail_held { … }` block (lines 174-187) is `if mail_held { gone = sweep_held(&store, ws, keep, SystemTime::now()); }`. All the rest stays: `gone.clear()`, `holder` with `swept = mail_held`, the name choice, the record, the two error lines, and the `remove_maildir_held` loop after the write.
  - `join` keeps its signature and its doc text, and its body is `join_within(paths, top, common_dir, session, kind, name, git_bound, keep, WAIT)`. In the doc text, change only the bounds: `mail/lock` at most `WAIT`, `lock` at most `LOCK_WAIT`. The doc of `join_within`: "[`join`] with the bound of `mail/lock` given (`join` gives [`WAIT`]). A test that holds `mail/lock` gives zero, so it waits for nothing." `holder`, `leave` and `no_unread` do not change.
- [x] 20. Run `cargo test -p zygo-workspace --locked --test enlist`. Result: 22 passed, 0 failed. The 6 tests that keep their name of today (`enlist_a_linked_worktree_joins_the_workspace_of_the_main_checkout`, `enlist_join_keeps_an_existing_state`, `enlist_join_refuses_a_state_that_cannot_be_read`, `enlist_sync_for_workspace_is_unconfirmed_for_an_enlisted_state`, `enlist_old_mail_of_a_stale_record_is_not_handed_over`, `enlist_up_refuses_a_pane_name_that_a_live_direct_member_holds`) pass with no change of their text.
- [x] 21. Run `cargo test -p zygo-workspace -p zygo-launch -p zygo --locked --no-fail-fast`. Result: 0 failed. The callers of `join`, `leave` and `enlist::WAIT` (`crates/zygo-launch/src/launcher.rs:597`, `crates/zygo/src/cmd/mail.rs:474`, `crates/zygo/tests/auto_enlist.rs`) compile and pass with no change.
- [x] 22. Commit (code, tests and the spec row of step 15): `feat(workspace): enlist::sweep as a function and the 5 s bound of lock (E§5.2, E§5.6)`.

### Task 5: the test-edit check and the last checks

- [x] 23. Run `sh scripts/check-test-edits.sh $(git merge-base HEAD origin/phase-5) docs/work/phase5/nodes/EN-1.md` (`graph.md:134`). Result now: exit 1; the lines are the 6 renames of step 11 and one `literals <file>: <delta>` line for each of `crates/zygo-workspace/tests/enlist.rs` and `crates/zygo-workspace/tests/state.rs`. Another kind of line (`removed`, `ignore`, a changed attribute) is a fault of the work: correct the test file, not the list.
- [x] 24. Add at the end of this node file the section `## Test logic edits` with one entry for each line of step 23. The 6 rename entries:

```
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_join_creates_the_state_and_a_direct_member -> enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_two_sessions_in_one_folder_have_different_names -> enlist_choose_passes_over_a_live_direct_name — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_an_explicit_name_is_taken_or_refused -> enlist_choose_refuses_a_held_explicit_name — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_a_stale_record_of_a_dead_session_goes_at_the_next_join -> enlist_sweep_removes_a_stale_record_with_no_unread_mail — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_a_stale_record_with_unread_mail_stays_ended -> enlist_sweep_keeps_a_stale_record_with_unread_mail_as_ended — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_derived_names_are_valid_member_names -> enlist_slug_table — the name of E§11 step 3 (Acceptance)
```

  For each `literals` line that the check printed, the entry is `- `, then the printed line, then ` — the new tests of E§11 steps 1 and 3; no literal of a test of today is removed`. Each delta must have only `+` parts; a `-` part is a fault of the work. If the check prints a rename in another form, use the printed form.
- [x] 25. Run the command of step 23 again. Result: exit 0, no line. Commit: `docs(phase-5): test logic edits of node EN-1`.
- [x] 26. Run `cargo fmt --all --check`. Result: exit 0, no output. (When it fails: run `cargo fmt --all`, commit `style: cargo fmt`, run the check again.)
- [x] 27. Run `cargo test -p zygo-workspace -p zygo-core --locked enlist_`. Result: 0 failed and nothing ignored. `zygo-core` runs 3 tests (`enlist_marker_…`). `zygo-workspace` runs 26: 4 in `tests/state.rs` (the names of E§11 step 1) and 22 in `tests/enlist.rs` (the 15 names of E§11 step 3, the 6 names of step 20 and the guard test of step 17). Find each of the 22 names of E§11 steps 1, 2 and 3 in the output with ` ... ok`.
- [x] 28. Run `cargo test -p zygo-scan --test forbidden_content`. Result: 0 failed.

### Requirement to step

| Requirement | Step |
|---|---|
| E§11 step 1: 3 fields, `live_launcher` rule, `live_direct`; 4 tests | 4 to 9 |
| E§11 step 2, E§6 `view.json`: `Member.direct`; 3 tests | 1, 2 |
| E§11 step 3, E§5.3: slug table, name choice; 9 tests | 11 to 13 |
| E§5.2: the new state; the 5 s bound of `lock` by a constant that a test reads | 11 (row 1), 16, 19 |
| E§5.6: the sweep as a function; 5 tests; `join` calls the same core | 11 (rows 4, 5), 17 to 20 |
| Lead decision: the guard of `join` stays; its test | 17 (`enlist_join_does_not_take_a_stale_key_while_mail_lock_is_held`), 19 |
| E§13 item 3 (a linked worktree and the main checkout: one workspace, two names) | 20: `enlist_a_linked_worktree_joins_the_workspace_of_the_main_checkout`, not changed |
| E§13 item 8 (exit with and with no unread mail; the next session reads the mail) | 20: the same test (`leave`); step 12: `enlist_choose_takes_the_key_of_a_stale_record` |
| E§13 item 12 (no pane member test changes its text) | 21; 23 (no `-` literal) |
| Premise; the change-log line | 15 |
| No wall-clock test; no real `claude`, `opencode`, `tmux` | 17 (`now` and the message time are given; the bound of each held-lock test is zero); the tests of `join` use `no-such-tmux` and a held file lock as the live session |
| Review focus | No "Review focus" line of `graph.md` names EN-1 (lines 159 and 160 name EN-3, EN-4, EN-6, EN-7) |

## Test logic edits

- renamed crates/zygo-workspace/tests/enlist.rs::enlist_join_creates_the_state_and_a_direct_member -> enlist_new_state_is_down_with_no_tmux_field_and_passes_the_read_check — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_two_sessions_in_one_folder_have_different_names -> enlist_choose_passes_over_a_live_direct_name — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_an_explicit_name_is_taken_or_refused -> enlist_choose_refuses_a_held_explicit_name — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_a_stale_record_of_a_dead_session_goes_at_the_next_join -> enlist_sweep_removes_a_stale_record_with_no_unread_mail — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_a_stale_record_with_unread_mail_stays_ended -> enlist_sweep_keeps_a_stale_record_with_unread_mail_as_ended — the name of E§11 step 3 (Acceptance)
- renamed crates/zygo-workspace/tests/enlist.rs::enlist_derived_names_are_valid_member_names -> enlist_slug_table — the name of E§11 step 3 (Acceptance)
- literals crates/zygo-workspace/tests/enlist.rs: +"" x1, +"---" x1, +"0123456789abcdef" x1, +"2026-plan" x1, +"Phase-5" x1, +"a" x2, +"app" x17, +"app-2" x2, +"app-3" x1, +"b" x1, +"edge" x2, +"elena" x2, +"fedcba9876543210" x1, +"kaaaaaaab" x8, +"kaaaaaaac" x4, +"kaaaaaaad" x2, +"kaaaaaa{}{}" x1, +"kept" x2, +"lead" x1, +"mail" x1, +"mail/lock" x2, +"my repo" x1, +"my-repo" x1, +"none" x1, +"old" x3, +"phase-5" x1, +"s" x1, +"seed" x2, +"session" x1, +"src" x5, +"the body" x1, +"w-2026-plan" x1, +"zygo-app" x1, +"{}" x1, +"{}-{}" x1, +0 x2, +1 x7, +101 x1, +1_700_000_000 x1, +2 x2, +26 x2, +31 x2, +5 x1, +8 x1, +b'a' x2 — the new tests of E§11 steps 1 and 3 and of the review round 2; no literal of a test of today is removed
- literals crates/zygo-workspace/tests/state.rs: +".." x1, +"01DEAD" x3, +"01LIVE" x7, +"auto_enlisted" x2, +"claude-code" x3, +"direct" x2, +"kaaaaaaaa" x4, +"kbbbbbbbb" x3, +"kccccccca" x1, +"kddddddda" x2, +"kind" x1, +"launch" x1, +"members" x5, +"name_derived" x2, +"pid" x1, +"running" x1, +"state" x1, +"t" x1, +"token" x1 — the new tests of E§11 steps 1 and 3; no literal of a test of today is removed
