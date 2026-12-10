#![cfg(unix)]
//! MS-18: zygo mail send|read|ls|watch with addresses, the sync line, the sync child of the watch and the doctor twin
//! line (mail sync design S§7.1, S§7.2, S§7.5, S§8.1 rows 1 and 3, S§8.6 "At send", S§10.3, S§10.5; S§19 #4 CLI send
//! part, #21 CLI part, #28). The send tests call the entries of the plugin `zygo-mail` in process (`plugin_verb`) with a
//! fixed clock, a counting spawn seam of the plugin, no wake and an hour of secret-pass budget; the binary runs the
//! stub agents of `Harness` only. `zygo mail watch` is the plugin's: its loop, its sync start before each look and the
//! rate limit are tested in `plugins/zygo-mail/tests/command.rs`. No agent runs. The in-process sync (`sync_in`) runs git through the production `zygo_plugins::sync::git_command`, which reads the global
//! git config by design; only the git that a test starts itself (`git_cmd`) is kept from it.
mod common;

use std::ffi::OsStr;
use std::path::Path;
use std::process::Output;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zygo::cmd::mail::plugin_verb;
use zygo_core::Agent;
use zygo_hooks::mail_sync::{pending, read_last_start, write_cache, write_last_start, MemberCache, SyncPaths};
use zygo_plugin_host::session::SessionOpts;
use zygo_plugin_host::{ExecCall, ExecFn, Form, ProcessOutput};
use zygo_redact::secret::DeadlinePolicy;
use zygo_workspace::mail::{mail_dir, Message};
use zygo_workspace::state::{MemberRecord, Workspace};

use common::workspace::{Harness, WS_ID};

const ALICE: &str = "kaaaaaaaa";
const ELENA: &str = "keeeeeeee";
const ANON: &str = "knnnnnnnn";
const BOB: &str = "kbbbbbbbb";
/// 2023-11-14T22:13:20Z.
const T0: u64 = 1_700_000_000;
const SUBJECT: &str = "subj-mark-8r";
const BODY: &str = "body-mark-8r";
const SYNC_ON: &str = "[mail]\nhost = \"a\"\n[mail.workspace.app]\nsync = \"zygo/mail\"\n";
const NO_NAME: &str = "zygo: remote mail needs a sender name; give this member a name in the loadout or with --name";
const SYNC_OFF: &str = "zygo: mail sync is off for this workspace";
const WAIT: &str = "zygo: mail sync of app waits for the operator; run zygo mail sync or zygo up in a terminal";
const PUBLIC: &str = "zygo: the remote can be read without a login; mail sync refused";
const RESERVED: &str = "zygo: all, cli and zygo have no address; send to <name> or <name>@<host>";
const BAD_FORM: &str = "zygo: not an address; send to a member name, a pane key, all, or <name>@<host>";
const NO_HOST: &str = "zygo: set [mail] host to turn on mail sync; zygo does not publish the system host name";
const BAD_BRANCH: &str = "zygo: mail sync is off: sync in [mail.workspace.app] is not zygo/ and 1 to 32 of a-z, 0-9 and -";

fn at(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(s)
}
/// A built-in AWS access key id pattern match, split so the source holds no key.
fn aws() -> String {
    ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()
}
fn far() -> DeadlinePolicy {
    DeadlinePolicy { base: Duration::from_secs(3600), ..Default::default() }
}
/// S§7.2 (rewritten): the read, ls and watch line of a value with `@` that is not local.
fn not_local(v: &str) -> String {
    format!("zygo: {v} is not a local address; zygo mail read, ls and watch take a member of this machine\n")
}

/// `mail/sync/state.json` of `sp` with the JSON object `v` (the state the plugin's sync writes, S§8.3).
fn save(sp: &SyncPaths, v: serde_json::Value) {
    zygo_workspace::mail::ensure_mail_dir(&sp.mail).unwrap();
    zygo_workspace::mail::ensure_mail_dir(&sp.sync).unwrap();
    std::fs::write(&sp.state, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}
/// The exec seam of the plugin in a send (D49): each detached `zygo mail sync --ws-id <id> --background` records the
/// number of outbox files at that moment and returns at once; `fail` makes the start an error. `tmux` (the wake) finds no
/// server; any other program is refused.
fn spawn_seam(sp: SyncPaths, seen: Arc<Mutex<Vec<usize>>>, fail: bool) -> ExecFn {
    Arc::new(move |c: &ExecCall| match c.args.as_slice() {
        [m, s, flag, id, bg] if c.detached && c.program == "zygo" && m == "mail" && s == "sync" && flag == "--ws-id" && bg == "--background" => {
            assert_eq!(id, WS_ID);
            seen.lock().unwrap().push(pending(&sp).unwrap().len());
            if fail {
                Err("seam: no child".into())
            } else {
                Ok(ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() })
            }
        }
        _ if c.program == "tmux" => Ok(ProcessOutput { status: 1, stdout: Vec::new(), stderr: b"no server".to_vec() }),
        _ => Err(format!("{} {:?}: not a program of the test seam", c.program, c.args)),
    })
}
/// One machine with no remote: `Harness::no_tmux`, config `SYNC_ON` (host `a`), workspace `app` with ALICE `alice`,
/// ELENA `elena`, ANON (no name), and a member cache that holds `bob@b`.
struct X {
    h: Harness,
    w: Workspace,
    sp: SyncPaths,
    seen: Arc<Mutex<Vec<usize>>>,
}
fn setup() -> X {
    let h = Harness::no_tmux();
    h.config(SYNC_ON);
    let w = h.seed(WS_ID, &mut |w| {
        for (k, n) in [(ALICE, Some("alice")), (ELENA, Some("elena")), (ANON, None)] {
            w.members.insert(k.to_string(), MemberRecord { name: n.map(String::from), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
        }
    });
    let sp = SyncPaths::new(&h.paths, WS_ID).unwrap();
    cache(&sp, &[("b", &["bob"])]);
    X { h, w, sp, seen: Arc::default() }
}
fn config(x: &X, text: &str) {
    x.h.config(text);
}
fn cache(sp: &SyncPaths, hosts: &[(&str, &[&str])]) {
    let mut c = MemberCache::default();
    for (h, ns) in hosts {
        c.hosts.insert((*h).into(), ns.iter().map(|n| (*n).to_string()).collect());
    }
    write_cache(sp, &c).unwrap();
}
/// The session options of a send: the fixed clock, the secret-pass `policy`, the spawn seam of `x`.
fn opts_of(sp: &SyncPaths, seen: &Arc<Mutex<Vec<usize>>>, fail: bool, policy: DeadlinePolicy) -> SessionOpts {
    SessionOpts {
        clock: Some(Arc::new(|| at(T0))),
        exec_seam: Some(spawn_seam(sp.clone(), Arc::clone(seen), fail)),
        secret_policy: Some(policy),
        ..Default::default()
    }
}
/// The entry `send` of the plugin from `pane` with SUBJECT and `body`, as a shell command gives it after its parse:
/// (exit code, stdout, stderr). A form that is not the command line, so the entry takes the protocol of `verb.rs`.
fn send_with(h: &Harness, opts: SessionOpts, pane: Option<&str>, to: &str, subject: &str, body: &str) -> (i32, String, String) {
    let args = vec!["send".to_string(), WS_ID.to_string(), pane.unwrap_or("-").to_string(), to.to_string(), subject.to_string(), body.to_string()];
    match plugin_verb(&h.paths, None, args, Form::Slash { left: Duration::from_secs(600) }, opts) {
        Ok(o) => (o.code, o.stdout, o.stderr),
        Err(e) => (1, String::new(), format!("{e}\n")),
    }
}
/// [`send_with`] on the machine `x` with SUBJECT.
fn send_p(x: &X, pane: Option<&str>, to: &str, body: &str, fail: bool, policy: DeadlinePolicy) -> (i32, String, String) {
    send_with(&x.h, opts_of(&x.sp, &x.seen, fail, policy), pane, to, SUBJECT, body)
}
fn send(x: &X, pane: Option<&str>, to: &str, body: &str) -> (i32, String, String) {
    send_p(x, pane, to, body, false, far())
}
/// A refusal: exit 1, no stdout, `line` on stderr.
fn refused(r: (i32, String, String), line: &str) {
    assert_eq!(r, (1, String::new(), format!("{line}\n")));
}
fn spawns(x: &X) -> Vec<usize> {
    x.seen.lock().unwrap().clone()
}
fn new_ids(x: &X, key: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(mail_dir(&x.h.paths, WS_ID).join(key).join("new")) else { return Vec::new() };
    let mut v: Vec<String> = rd.map(|e| e.unwrap().path().file_stem().unwrap().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
fn errors(x: &X) -> String {
    std::fs::read_to_string(x.h.store(WS_ID).dir().join("errors.log")).unwrap_or_default()
}
/// Nothing in `outbox/` or `outbox/tmp/`, and no child started.
fn nothing_sent(x: &X) {
    assert!(pending(&x.sp).unwrap().is_empty());
    assert!(!x.sp.outbox_tmp.exists() || std::fs::read_dir(&x.sp.outbox_tmp).unwrap().next().is_none());
    assert!(spawns(x).is_empty());
}
/// `zygo <args>` with `ZYGO_WORKSPACE = WS_ID` and `extra`.
fn zygo(h: &Harness, args: &[&str], extra: &[(&str, &OsStr)]) -> Output {
    let mut env = vec![("ZYGO_WORKSPACE", OsStr::new(WS_ID))];
    env.extend_from_slice(extra);
    h.zygo(args, &env).output().unwrap()
}
fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// Delivers one message to each target of `to` as the plugin `zygo-mail` does (the core has no send): the ids, in target
/// order. Every target must take it.
fn deliver(
    paths: &zygo_core::paths::Paths,
    ws: &zygo_workspace::state::Workspace,
    from: Option<&str>,
    to: &str,
    subject: &str,
    body: &str,
    now: std::time::SystemTime,
) -> Vec<String> {
    use zygo_workspace::mail::{names, Delivery, Message, MAIL_LOCK_WAIT};
    let d = Delivery::begin(&zygo_workspace::state::Store::open(paths, &ws.id), MAIL_LOCK_WAIT).unwrap();
    let sender = names::sender(d.workspace(), from);
    names::resolve(d.workspace(), to, from)
        .unwrap()
        .into_iter()
        .map(|t| {
            let label = t.name.unwrap_or_else(|| t.key.clone());
            let m = Message::new(&sender, &label, subject, body, now).unwrap();
            d.deliver(&t.key, &label, &m, zygo_config::MailConfig::default().max_unread).unwrap();
            m.id
        })
        .collect()
}

#[test] // C1: S§8.6 "At send", S§19 #4 CLI send part
fn remote_send_with_an_aws_key_exits_1_with_the_pattern_id_and_writes_nothing() {
    let x = setup();
    let r = send(&x, Some(ALICE), "bob@b", &format!("{BODY} {}", aws()));
    assert!(!r.2.contains(&aws()));
    refused(r, "zygo: message not sent: it holds a secret (aws_access_key_id)");
    nothing_sent(&x);
}

#[test] // C2: S§8.6 "At send": the check could not run (the test hook `expire_after_scans`, `secret.rs:18-19`)
fn remote_send_when_the_secret_check_cannot_run_exits_1_and_writes_nothing() {
    let x = setup();
    let r = send_p(&x, Some(ALICE), "bob@b", BODY, false, DeadlinePolicy { expire_after_scans: Some(0), ..far() });
    refused(r, "zygo: message not sent: the secret check could not run (secret_timeout); send it again");
    nothing_sent(&x);
}

#[test] // C3: S§7.2 remote address, S§8.1 row 1, S§19 #22 send part
fn clear_remote_send_writes_one_outbox_file_then_starts_one_child_with_no_gap() {
    let x = setup();
    write_last_start(&x.sp, T0).unwrap(); // the hook gap (60 s) would skip a start now
    let (code, o, e) = send(&x, Some(ALICE), "bob@b", BODY);
    assert_eq!((code, e.as_str()), (0, ""));
    let files = pending(&x.sp).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(o, format!("sent {} to bob@b\n", files[0].0));
    let m: Message = serde_json::from_slice(&std::fs::read(&files[0].1).unwrap()).unwrap();
    assert_eq!(
        (m.from.as_str(), m.to.as_str(), m.subject.as_str(), m.body.as_str(), m.sent_at.as_str()),
        ("alice@a", "bob@b", SUBJECT, BODY, "2023-11-14T22:13:20Z")
    );
    assert_eq!(spawns(&x), vec![1]); // one child, after the outbox link
    assert_eq!(read_last_start(&x.sp), Some(T0)); // a send writes no last_start
}

#[test] // C4: S§8.1 (a child that does not start), S-C1, S-C2
fn a_child_that_does_not_start_keeps_the_send_and_writes_one_errors_log_line() {
    let x = setup();
    let (code, o, e) = send_p(&x, Some(ALICE), "bob@b", BODY, true, far());
    assert_eq!((code, e.as_str()), (0, ""));
    assert!(o.ends_with(" to bob@b\n"), "{o}");
    assert_eq!(pending(&x.sp).unwrap().len(), 1);
    assert_eq!(spawns(&x), vec![1]);
    let log = errors(&x);
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("mail send: cannot start the mail sync child: "), "{log}");
    for s in [SUBJECT, BODY, "bob", "alice", "@"] {
        assert!(!log.contains(s), "{s} in {log}");
    }
}

#[test] // C5: S§7.2 refusal 1, S§19 #21 CLI part
fn cli_with_no_zygo_pane_and_a_member_with_no_name_get_the_sender_name_line() {
    let x = setup();
    refused(send(&x, None, "bob@b", BODY), NO_NAME);
    refused(send(&x, Some(ANON), "bob@b", BODY), NO_NAME);
    nothing_sent(&x);
    let o = zygo(&x.h, &["mail", "send", "bob@b", "--subject", SUBJECT], &[]); // the binary: `cli`, no ZYGO_PANE
    assert_eq!((o.status.code(), out(&o), err(&o)), (Some(1), String::new(), format!("{NO_NAME}\n")));
    assert!(pending(&x.sp).unwrap().is_empty());
}

#[test] // C6: S§7.2 (MS-19 lines), S§19 #21 CLI part
fn reserved_and_bad_addresses_are_refused() {
    let x = setup();
    for to in ["cli@b", "zygo@b", "all@b", "cli@a"] {
        refused(send(&x, Some(ALICE), to, BODY), RESERVED);
    }
    for to in ["Bob@b", "bob@B", "bob@", "@b", "bob@b@c", "kabcdefgh@b"] {
        refused(send(&x, Some(ALICE), to, BODY), BAD_FORM);
    }
    nothing_sent(&x);
    assert!(new_ids(&x, ELENA).is_empty() && new_ids(&x, ALICE).is_empty());
    let o = zygo(&x.h, &["mail", "send", "cli@b"], &[("ZYGO_PANE", OsStr::new(ALICE))]);
    assert_eq!((o.status.code(), out(&o), err(&o)), (Some(1), String::new(), format!("{RESERVED}\n")));
}

#[test] // C7: S§7.2 local host
fn own_host_address_is_a_local_send() {
    let x = setup();
    let (code, o, e) = send(&x, Some(ALICE), "elena@a", BODY);
    assert_eq!((code, e.as_str()), (0, ""));
    let ids = new_ids(&x, ELENA);
    assert_eq!(ids.len(), 1);
    assert_eq!(o, format!("sent {} to elena\n", ids[0]));
    let f = mail_dir(&x.h.paths, WS_ID).join(ELENA).join("new").join(format!("{}.json", ids[0]));
    let m: Message = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
    assert_eq!((m.from.as_str(), m.to.as_str()), ("alice", "elena"));
    nothing_sent(&x);
}

#[test] // C8: S§7.2 refusals 2-4; with sync off there is no local host
fn the_other_s7_2_refusals_write_nothing() {
    let x = setup();
    refused(send(&x, Some(ALICE), "carol@b", BODY), "zygo: unknown address; known addresses: bob@b");
    save(&x.sp, serde_json::json!({"public": {"url_sha256": ["0".repeat(64)], "verdict": "public", "at": T0}}));
    refused(send(&x, Some(ALICE), "bob@b", BODY), PUBLIC);
    config(&x, "");
    refused(send(&x, Some(ALICE), "bob@b", BODY), SYNC_OFF);
    refused(send(&x, Some(ALICE), "elena@a", BODY), SYNC_OFF);
    nothing_sent(&x);
    let (code, o, _) = send(&x, Some(ALICE), "elena", BODY);
    assert_eq!((code, o.ends_with(" to elena\n")), (0, true));
}

#[test] // E§7.2, E AU13, E§11 step 9
fn enlist_remote_send_is_refused_for_an_enlisted_state() {
    let mut x = setup();
    x.w =
        x.h.store(WS_ID)
            .update(Duration::from_secs(5), &mut |w| {
                w.auto_enlisted = true;
                w.members.get_mut(ALICE).unwrap().direct = true;
                Ok(())
            })
            .unwrap();
    refused(send(&x, Some(ALICE), "bob@b", BODY), WAIT);
    refused(send(&x, Some(ALICE), "alice@a", BODY), WAIT);
    nothing_sent(&x);
}

#[test] // C9: S§8.1 row 1, S§7.6 step 4 (FX-28): mail/lock held exclusive for the whole wait
fn remote_send_with_mail_lock_held_is_busy_and_starts_no_child() {
    let x = setup();
    let lock =
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(mail_dir(&x.h.paths, WS_ID).join("lock")).unwrap();
    fs4::FileExt::try_lock(&lock).unwrap();
    refused(send(&x, Some(ALICE), "bob@b", BODY), "zygo: mail is busy; try again");
    nothing_sent(&x);
    drop(lock);
    let (code, o, e) = send(&x, Some(ALICE), "bob@b", BODY);
    assert_eq!((code, o.ends_with(" to bob@b\n"), e.as_str()), (0, true, ""));
    assert_eq!(spawns(&x), vec![1]);
}

#[test] // C10: S§8.1 row 1 (FX-28): no workspace.json under mail/lock refuses and writes no state; the binary refuses first
fn remote_send_with_no_workspace_state_is_refused_and_starts_no_child() {
    let x = setup();
    let state = x.h.store(WS_ID).dir().join("workspace.json");
    std::fs::remove_file(&state).unwrap();
    refused(send(&x, Some(ALICE), "bob@b", BODY), "zygo: the workspace has no state; nothing sent");
    nothing_sent(&x);
    assert!(std::fs::symlink_metadata(&state).is_err());
    // The binary reads the state first (`workspace_of`), so it refuses with its own line before the send: with
    // ZYGO_WORKSPACE set, `zygo: no workspace with id <id>` (the line of `workspace_of`, as `ws` and `down` give it;
    // FX-28 step 10).
    let o = zygo(&x.h, &["mail", "send", "bob@b", "--subject", SUBJECT], &[]);
    assert_eq!((o.status.code(), out(&o), err(&o)), (Some(1), String::new(), format!("zygo: no workspace with id {WS_ID}\n")));
    nothing_sent(&x);
    assert!(std::fs::symlink_metadata(&state).is_err());
}

#[test] // R1: S§7.2 (rewritten): a value with `@` that is not local is refused in read, ls and watch
fn read_ls_and_watch_refuse_a_value_with_at_that_is_not_local() {
    let x = setup();
    for v in ["bob@b", "cli@a", "Bob@a"] {
        for args in [vec!["mail", "read", "--name", v], vec!["mail", "ls", v], vec!["mail", "watch", v, "--timeout", "0s"]] {
            let o = zygo(&x.h, &args, &[]);
            assert_eq!((o.status.code(), out(&o), err(&o)), (Some(1), String::new(), not_local(v)), "{args:?}");
        }
    }
    config(&x, ""); // sync off: no local host
    let o = zygo(&x.h, &["mail", "ls", "elena@a"], &[]);
    assert_eq!((o.status.code(), err(&o)), (Some(1), not_local("elena@a")));
}

#[test] // R2: S§7.2: `<name>@<own host>` works as `<name>`
fn own_host_address_works_as_the_bare_name_in_ls_read_and_watch() {
    let x = setup();
    let id = deliver(&x.h.paths, &x.w, None, "elena", SUBJECT, BODY, at(T0))[0].clone();
    let line = format!("{id} cli {SUBJECT}\n");
    // Review round 2 F3: the own host needs sync on (S§7.2), so the binary watch is held by the rate limit (S§8.4)
    // and starts no background child.
    let last = recent_start(&x.sp);
    for args in [&["mail", "ls", "elena@a"][..], &["mail", "ls", "elena"][..], &["mail", "watch", "elena@a", "--timeout", "0s"][..]] {
        let o = zygo(&x.h, args, &[]);
        assert_eq!((o.status.code(), out(&o)), (Some(0), line.clone()), "{args:?}: {}", err(&o));
    }
    let o = zygo(&x.h, &["mail", "read", "--name", "elena@a"], &[]);
    assert_eq!((o.status.code(), out(&o)), (Some(0), format!("{id} cli 2023-11-14T22:13:20Z {SUBJECT}\n  {BODY}\n")), "{}", err(&o));
    assert_eq!(read_last_start(&x.sp), Some(last)); // a start writes its own time first
}

/// Review round 2 F3: writes `mail/sync/last_start` 1 s before the system time and returns it, so a binary watch
/// within the 60 s `sync_gap` starts no child (S§8.4); a start would write a later time, so the value shows a start.
fn recent_start(sp: &SyncPaths) -> u64 {
    let last = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() - 1;
    write_last_start(sp, last).unwrap();
    last
}

/// `zygo mail ls` (exit 0): its stdout.
fn ls(x: &X) -> String {
    let o = zygo(&x.h, &["mail", "ls"], &[]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    out(&o)
}
const MEMBERS: &str = "kaaaaaaaa alice 0\nkeeeeeeee elena 0\nknnnnnnnn - 0\n";

#[test] // L1: S§10.3 (rewritten): the sync line
fn ls_ends_with_the_sync_line() {
    let x = setup();
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: last sync never, 0 in the outbox, 0 refused\n"));
    save(&x.sp, serde_json::json!({"last_ok": T0}));
    std::fs::create_dir_all(&x.sp.refused).unwrap();
    for (d, n) in [(&x.sp.outbox, 1u128), (&x.sp.outbox, 2), (&x.sp.refused, 3)] {
        std::fs::write(d.join(format!("{}.json", ulid::Ulid::from_parts(T0 * 1000, n))), "{}").unwrap();
    }
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: last sync 2023-11-14T22:13:20Z, 2 in the outbox, 1 refused\n"));
    save(&x.sp, serde_json::json!({"last_ok": T0, "last_error": "fetch"}));
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: last sync 2023-11-14T22:13:20Z, 2 in the outbox, 1 refused, last error fetch\n"));
    std::fs::write(&x.sp.state, "[]").unwrap(); // not an object: `load` refuses it
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: last sync -, 2 in the outbox, 1 refused\n"));
}

#[test] // E§7.2, E§11 step 9
fn enlist_mail_ls_shows_the_waiting_sync_line() {
    let x = setup();
    let enlisted = |on: bool| {
        x.h.store(WS_ID)
            .update(Duration::from_secs(5), &mut |w| {
                w.auto_enlisted = on;
                Ok(())
            })
            .unwrap();
    };
    enlisted(true);
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: off until the operator runs zygo mail sync or zygo up for this workspace\n"));
    enlisted(false);
    assert_eq!(ls(&x), format!("{MEMBERS}mail sync: last sync never, 0 in the outbox, 0 refused\n"));
}

#[test] // L2: S§7.1, S§10.3 (rewritten): the off cases
fn ls_sync_line_off_cases() {
    let x = setup();
    config(&x, "[mail.workspace.app]\nsync = \"zygo/mail\"\n");
    assert_eq!(ls(&x), format!("{MEMBERS}{NO_HOST}\n"));
    config(&x, "[mail]\nhost = \"a\"\n[mail.workspace.app]\nsync = \"main\"\n");
    assert_eq!(ls(&x), format!("{MEMBERS}{BAD_BRANCH}\n"));
    config(&x, "[mail]\nhost = \"a\"\n");
    assert_eq!(ls(&x), MEMBERS);
    config(&x, "[mail\n");
    assert_eq!(ls(&x), MEMBERS);
}

/// `git` with no global or system config and no template folder (MS-18 review F4), so the hooks, signing, templates
/// and `insteadOf` rules of the user who runs the tests cannot change a result. Every git that a test starts is made
/// here.
fn git_cmd() -> std::process::Command {
    let mut c = std::process::Command::new("git");
    c.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_TEMPLATE_DIR", "");
    c
}

/// `git -c user.name=t -c user.email=t@t.invalid -c commit.gpgSign=false <args>` in `dir`; panics on a non-zero
/// exit; the stdout without its trailing newline. (Copied from `tests/mail_sync_cli.rs`.)
fn git(dir: &Path, args: &[&str]) -> String {
    let o = git_cmd()
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid", "-c", "commit.gpgSign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", err(&o));
    out(&o).trim_end().to_string()
}

/// A bare repository `bare.git` with one commit on `main` (pushed from a seed clone), and its `file://` URL.
/// (Copied from `tests/mail_sync_cli.rs`.)
struct Remote {
    _t: tempfile::TempDir,
    url: String,
}
fn remote() -> Remote {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().canonicalize().unwrap();
    git(&p, &["init", "-q", "--bare", "bare.git"]);
    let url = format!("file://{}", p.join("bare.git").display());
    git(&p, &["clone", "-q", &url, "seed"]);
    std::fs::write(p.join("seed/README"), "x\n").unwrap();
    git(&p.join("seed"), &["add", "README"]);
    git(&p.join("seed"), &["commit", "-q", "-m", "seed"]);
    git(&p.join("seed"), &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    Remote { _t: t, url }
}

/// One machine: a scratch home whose `repo` is a clone of `r`, `git` linked into `bin`, the config of `host` with
/// `[mail.workspace.app]` `sync = "zygo/mail"`, and the workspace `app` (`WS_ID`) with the members
/// `(pane key, name)`. (Copied from `tests/mail_sync_cli.rs`, its `config` call inlined.)
fn machine(r: &Remote, host: &str, members: &[(&str, &str)]) -> Harness {
    let h = Harness::no_tmux();
    git(h.root(), &["clone", "-q", &r.url, "repo"]);
    std::os::unix::fs::symlink(which::which("git").unwrap(), h.bin.join("git")).unwrap();
    let text = format!("[mail]\nhost = \"{host}\"\n[mail.workspace.app]\nsync = \"zygo/mail\"\n");
    h.config(&text);
    h.seed(WS_ID, &mut |w| {
        for (k, n) in members {
            w.members.insert(k.to_string(), MemberRecord { name: Some(n.to_string()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
        }
    });
    h
}

/// No child starts in an in-process sync.
/// What one sync did: the outbox files pushed and the messages delivered (the summary line of `zygo mail sync`).
struct Report {
    pushed: usize,
    delivered: usize,
}

/// One in-process sync of machine `h` (the plugin's verb `sync`, PH-22) with the fixed clock and an hour of
/// secret-pass budget. The binary sync takes the 200 ms default, which a slow machine can miss at the commit-time
/// secret check (global constraint: no deadline test in CI). The plugin's program starts (the wake after an import, the
/// sync child) do nothing (MS-13 tests the wake). It must end with its summary line.
fn sync_in(h: &Harness) -> Report {
    let none = std::sync::Arc::new(|_: &ExecCall| Ok(ProcessOutput { status: 0, stdout: Vec::new(), stderr: Vec::new() }));
    let opts = SessionOpts { clock: Some(Arc::new(|| at(T0))), secret_policy: Some(far()), exec_seam: Some(none), ..Default::default() };
    let o = plugin_verb(&h.paths, None, vec!["sync".into(), WS_ID.into()], Form::Slash { left: Duration::from_secs(600) }, opts).unwrap();
    assert_eq!(o.code, 0, "{}", o.stderr);
    let last = o.stdout.lines().last().unwrap_or_default();
    let counts = last.strip_prefix("zygo: mail sync: ").and_then(|r| r.strip_suffix(" delivered")).and_then(|r| r.split_once(" sent, "));
    let (pushed, delivered) = counts.unwrap_or_else(|| panic!("no summary line: {}", o.stdout));
    Report { pushed: pushed.parse().unwrap(), delivered: delivered.parse().unwrap() }
}

/// Machines `b` (`bob`) and `a` (`alice`) on one remote, each synced in process; then `alice` sends `bob@b` the
/// subject `\x1b[2Jhi` through the entry `send` (one child through the counting seam), and `a` pushes it in process.
/// Returns (remote, b, a, the message id).
fn sent_to_bob() -> (Remote, Harness, Harness, String) {
    let r = remote();
    let b = machine(&r, "b", &[(BOB, "bob")]);
    let a = machine(&r, "a", &[(ALICE, "alice")]);
    sync_in(&b); // makes the branch; registers b
    sync_in(&a); // a's member cache now holds bob@b
    let spa = SyncPaths::new(&a.paths, WS_ID).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (code, _, e) = send_with(&a, opts_of(&spa, &seen, false, far()), Some(ALICE), "bob@b", "\u{1b}[2Jhi", BODY);
    assert_eq!(code, 0, "{e}");
    let id = pending(&spa).unwrap()[0].0.to_string();
    assert_eq!(*seen.lock().unwrap(), vec![1]);
    assert_eq!(sync_in(&a).pushed, 1); // pushes the message
    (r, b, a, id)
}

/// The file names in `mail/<key>/new/` of `h`; empty when absent.
fn new_of(h: &Harness, key: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(mail_dir(&h.paths, WS_ID).join(key).join("new")) else { return Vec::new() };
    rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

/// The binary `zygo mail watch bob --timeout 0s` and then `zygo mail read --name bob` on `b`: each prints the
/// subject `\x1b[2Jhi` of message `id` escaped and no ESC byte.
fn watch_and_read_escape(b: &Harness, id: &str) {
    let w = zygo(b, &["mail", "watch", "bob", "--timeout", "0s"], &[]);
    assert_eq!(w.status.code(), Some(0), "{}", err(&w));
    assert_eq!(out(&w), format!("{id} alice@a \\u{{1b}}[2Jhi\n"));
    assert!(!w.stdout.contains(&0x1b));
    let rd = zygo(b, &["mail", "read", "--name", "bob"], &[]);
    assert_eq!(out(&rd), format!("{id} alice@a 2023-11-14T22:13:20Z \\u{{1b}}[2Jhi\n  {BODY}\n"));
    assert!(!rd.stdout.contains(&0x1b));
}

#[test] // W1: S§19 #28, S§10.5 (rewritten): watch and read print a remote subject escaped (an imported message)
fn watch_and_read_print_an_imported_remote_subject_escaped() {
    let (_r, b, _a, id) = sent_to_bob();
    assert_eq!(sync_in(&b).delivered, 1); // imported in process before the binary runs
    let sp = SyncPaths::new(&b.paths, WS_ID).unwrap();
    let last = recent_start(&sp); // review round 2 F3: the binary watch starts no background child
    watch_and_read_escape(&b, &id);
    assert_eq!(read_last_start(&sp), Some(last)); // a start writes its own time first
}

#[test] // W4: S§8.1 row 3 (rewritten, review F1/F3): the binary watch starts the real child; its import shows at a later look
#[ignore = "timing: background sync child"]
fn watch_starts_the_sync_child_and_shows_its_import_at_a_later_look() {
    let (_r, b, _a, id) = sent_to_bob();
    assert!(new_of(&b, BOB).is_empty()); // nothing imported before the watch
                                         // b's child sync has an empty outbox: no commit-time secret check runs; the 60 s timeout bounds the child's time.
    let w = zygo(&b, &["mail", "watch", "bob", "--timeout", "60s"], &[]);
    assert_eq!((w.status.code(), out(&w)), (Some(0), format!("{id} alice@a \\u{{1b}}[2Jhi\n")), "{}", err(&w));
}
