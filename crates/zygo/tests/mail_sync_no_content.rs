//! MS-22: the scanners of the no-mail-content check (mail sync design S-C2, S§6.5, S§19 #24 as rewritten
//! 2026-11-26): each finds a planted marker in a log, a state file, the usage store, a commit or a ref name. PH-22 (node
//! W1): the scenario walks run the real `zygo` binary with the plugin `zygo-mail` (the in-process walks went with the
//! crate `zygo-mail-sync`): `no_mail_content_after_the_sync_scenarios_*` (S§19 #1, #2, #4, #6, #9, #11, #12, #15,
//! #19, #20, #22 and #26) and `no_mail_content_after_the_branch_scenarios` (#7, #8, #10), each scanned by `Walk`, and
//! `no_mail_content_after_import_and_prune*` (#13, #14, #17, #18) and `no_mail_content_after_hooks_wake_and_text_*`
//! (#23, #27, #28; node W2), each scanned by `Walk`, and
//! `planted_values_fail_*`, which plant one forbidden value in each output and expect a finding. A scenario part that
//! needs an in-process seam of the removed crate (a forced push rejection, a crash point, an injected clock, probe
//! verdict or spawner, `expire_after_scans`) is not in a walk; `plugins/zygo-mail/tests/no_content.rs` holds those
//! seam scenarios (#3, #5, #14, #16, #17, #18 and #22), and records why #13 at full size (1200 messages) is not walked.
#![cfg(unix)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_hooks::mail_sync::SyncPaths;
use zygo_workspace::mail::mail_dir;
use zygo_workspace::state::{MemberRecord, Phase};

use common::workspace::{Harness, WS_ID};
use common::write_stdin;

const ALICE: &str = "kaaaaaaaa"; // A's member key
const A_NAME: &str = "alice-q7x";
const B_NAME: &str = "bob-q7x";
const HOST_A: &str = "apple-q7x"; // A's host
const HOST_B: &str = "birch-q7x"; // B's host
const HOST_B2: &str = "cedar-q7x"; // B's host after #19
const HOST_A2: &str = "delta-q7x"; // A's host after #9, and C's (the copy of A's state) in #11
const HOST_A3: &str = "elm-q7x"; // A's host after #11
const HOST_R1: &str = "fir-q7x"; // the file name of the #12 registry with 257 names
const HOST_R2: &str = "gum-q7x"; // the file name of the #12 registry whose `host` is not its name
const HOST_R3: &str = "hazel-q7x"; // the `host` of that registry
const SUBJ: &str = "subj-q7x"; // every subject starts with it
const BODY: &str = "body-q7x"; // every body holds it
const MARKERS: [&str; 12] = [SUBJ, BODY, A_NAME, B_NAME, HOST_A, HOST_B, HOST_B2, HOST_A2, HOST_A3, HOST_R1, HOST_R2, HOST_R3];
/// S§6.5: the message of every commit that zygo writes.
const MESSAGE: &str = "zygo mail [skip ci]\n";
/// S§6.5: the author and the committer of every commit that zygo writes.
const ZYGO_ID: &str = "zygo <zygo@zygo.invalid>";

/// The git variables that would make a child git read another repository, another config or another author
/// (the list of `plugins/zygo-mail/tests/common/mod.rs`).
const CLEARED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "ACT_CONFIG_DIR",
];

/// `git` with no global or system config and no template folder, so the hooks, signing, templates and `insteadOf`
/// rules of the user who runs the tests cannot change a result. Every git that the test starts is made here.
fn git_cmd() -> Command {
    let mut c = Command::new("git");
    for k in CLEARED {
        c.env_remove(k);
    }
    c.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_TEMPLATE_DIR", "");
    c
}

/// `git -c user.name=t -c user.email=t@t.invalid -c commit.gpgSign=false <args>` in `dir`; panics on a non-zero
/// exit; the stdout without its trailing newline.
fn git(dir: &Path, args: &[&str]) -> String {
    let o = git_cmd()
        .args(["-c", "user.name=t", "-c", "user.email=t@t.invalid", "-c", "commit.gpgSign=false"])
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?}: {}", err_of(&o));
    out_of(&o).trim_end().to_string()
}

/// A bare repository `bare.git` with one commit on `main` (pushed from a seed clone), and its `file://` URL.
struct Remote {
    _t: TempDir,
    bare: PathBuf,
}
fn remote() -> Remote {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().canonicalize().unwrap();
    // `main` named here: the hermetic git reads no `init.defaultBranch`, and a clone needs a HEAD that exists.
    git(&p, &["init", "-q", "--bare", "--initial-branch=main", "bare.git"]);
    let bare = p.join("bare.git");
    let url = format!("file://{}", bare.display());
    git(&p, &["clone", "-q", &url, "seed"]);
    std::fs::write(p.join("seed/README"), "x\n").unwrap();
    git(&p.join("seed"), &["add", "README"]);
    git(&p.join("seed"), &["commit", "-q", "-m", "seed"]);
    git(&p.join("seed"), &["push", "-q", "origin", "HEAD:refs/heads/main"]);
    Remote { _t: t, bare }
}

/// The user config of `h`: `[mail]` with `host` and `mail_keys`, `[mail.workspace.app]` sync on, then `tables`; then
/// the shared `common::NO_MARKETPLACE` (`Harness::config`, FX-23), so no marketplace is fetched.
fn config(h: &Harness, host: &str, mail_keys: &str, tables: &str) {
    h.config(&format!("[mail]\nhost = \"{host}\"\n{mail_keys}[mail.workspace.app]\nsync = \"zygo/mail\"\n{tables}"));
}

fn out_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn sp(h: &Harness) -> SyncPaths {
    SyncPaths::new(&h.paths, WS_ID).unwrap()
}
/// The `errors.log` of `h`; empty when the file does not exist (`scan` asserts that it exists where the walk expects
/// one). FX-26 re-plan review round 2 F4: a file that cannot be read, or that is not UTF-8, fails with its path.
fn errors(h: &Harness) -> String {
    let p = h.store(WS_ID).dir().join("errors.log");
    if std::fs::symlink_metadata(&p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return String::new();
    }
    String::from_utf8(read_file(&p, "scan")).unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", p.display()))
}

/// One finding `"<what> holds <marker>"` per marker of `markers` that occurs in `bytes` (not per occurrence), in
/// `markers` order; empty when clean.
fn text_findings(what: &str, bytes: &[u8], markers: &[&str]) -> Vec<String> {
    let text = searchable(bytes);
    markers.iter().filter(|m| has_marker(&text, m)).map(|m| format!("{what} holds {m}")).collect()
}

/// `bytes` as text for [`has_marker`]: the bytes themselves when they are UTF-8, else each invalid sequence replaced
/// by U+FFFD. An ASCII byte is never part of an invalid sequence, so an ASCII marker is in the text exactly when it
/// is in the bytes.
fn searchable(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes)
}

/// Whether the ASCII marker `m` is in `text` (made by [`searchable`]): a search for the literal `m` (`regex::escape`,
/// so no byte of `m` is a pattern). The search runs in the `regex` crates, which the dev profile builds optimized
/// (`Cargo.toml`). `str::contains` is compiled into this test target without optimization, and the sweeps of the homes
/// (each holds two 9 MB stub agents, read once per marker) took 15 % of the run time of this file with it. The search of
/// each marker is built once per process.
fn has_marker(text: &str, m: &str) -> bool {
    assert!(m.is_ascii(), "{m:?}: a marker is ASCII");
    static SEARCHES: Mutex<BTreeMap<String, regex::Regex>> = Mutex::new(BTreeMap::new());
    let search = SEARCHES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(m.to_string())
        .or_insert_with(|| regex::Regex::new(&regex::escape(m)).unwrap())
        .clone();
    search.is_match(text)
}

/// `workspace.json` at `path`: each `members.*.name` and `panes[].name` whose value is in `own` is the record's own
/// member name (M§6) and is removed; the rest is scanned for every marker.
fn workspace_findings(path: &Path, own: &[&str]) -> Vec<String> {
    // FX-26 re-plan review round 2 F4: a read error fails the scan with the path.
    let mut v: Value = serde_json::from_slice(&read_file(path, "scan")).unwrap();
    let own_name = |x: &Value| x.as_str().is_some_and(|s| own.contains(&s));
    if let Some(members) = v.get_mut("members").and_then(Value::as_object_mut) {
        for m in members.values_mut().filter_map(Value::as_object_mut) {
            if m.get("name").is_some_and(own_name) {
                m.remove("name");
            }
        }
    }
    if let Some(panes) = v.get_mut("panes").and_then(Value::as_array_mut) {
        for p in panes.iter_mut().filter_map(Value::as_object_mut) {
            if p.get("name").is_some_and(own_name) {
                p.remove("name");
            }
        }
    }
    text_findings(&path.display().to_string(), &serde_json::to_vec(&v).unwrap(), &MARKERS)
}

/// `mail/sync/state.json` at `path`: each key of `pushed` and `pending` that is not `registry/<h>.json` or
/// `ack/<h>.json` with `h` in `own_hosts` is a finding (S§7.5); the rest is scanned for every marker.
fn state_findings(path: &Path, own_hosts: &[&str]) -> Vec<String> {
    // FX-26 re-plan review round 2 F4: a read error fails the scan with the path.
    let mut v: Value = serde_json::from_slice(&read_file(path, "scan")).unwrap();
    let what = path.display().to_string();
    let own = |k: &str| own_hosts.iter().any(|h| k == format!("registry/{h}.json") || k == format!("ack/{h}.json"));
    let mut found = Vec::new();
    let obj = v.as_object_mut().unwrap();
    for field in ["pushed", "pending"] {
        if let Some(Value::Object(m)) = obj.remove(field) {
            found.extend(m.keys().filter(|k| !own(k)).map(|k| format!("{what} key {k} of {field} is not an own file")));
        }
    }
    found.extend(text_findings(&what, &serde_json::to_vec(&v).unwrap(), &MARKERS));
    found
}

/// Every commit object of `repo` (unreachable ones too, so a pruned history counts): the whole object (header and
/// message) is scanned for every marker; a commit not in `test_made` must have the message [`MESSAGE`] and the
/// author and committer [`ZYGO_ID`] (S§6.5). Returns the count of commits checked against S§6.5 (those not in
/// `test_made`) and the findings.
fn commit_findings(repo: &Path, test_made: &BTreeSet<String>) -> (usize, Vec<String>) {
    let all = git(repo, &["cat-file", "--batch-all-objects", "--batch-check=%(objecttype) %(objectname)"]);
    let (mut checked, mut found) = (0, Vec::new());
    // MS-22 review F3: a tag object (zygo writes none) is scanned whole for every marker.
    let tags: Vec<&str> = all.lines().filter_map(|l| l.strip_prefix("tag ")).collect();
    for (id, bytes) in tags.iter().zip(cat_objects(repo, "tag", &tags)) {
        found.extend(text_findings(&format!("{} tag {id}", repo.display()), &bytes, &MARKERS));
    }
    let commits: Vec<&str> = all.lines().filter_map(|l| l.strip_prefix("commit ")).collect();
    for (id, bytes) in commits.iter().copied().zip(cat_objects(repo, "commit", &commits)) {
        let what = format!("{} commit {id}", repo.display());
        found.extend(text_findings(&what, &bytes, &MARKERS));
        if test_made.contains(id) {
            continue;
        }
        checked += 1;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let (header, message) = text.split_once("\n\n").unwrap_or((&text, ""));
        if message != MESSAGE {
            found.push(format!("{what} has the message {message:?}, not {MESSAGE:?}"));
        }
        for role in ["author", "committer"] {
            let ok = header.lines().any(|l| l.starts_with(&format!("{role} {ZYGO_ID} ")));
            if !ok {
                found.push(format!("{what} has no {role} {ZYGO_ID}"));
            }
        }
    }
    (checked, found)
}

/// The bytes of each object of `ids` (each of type `kind`) of `repo`, in order, from one `git cat-file --batch` (one
/// process for the whole scan, not one per object). An object that is missing or of another type fails the scan.
fn cat_objects(repo: &Path, kind: &str, ids: &[&str]) -> Vec<Vec<u8>> {
    if ids.is_empty() {
        return Vec::new();
    }
    let mut ch = git_cmd()
        .args(["cat-file", "--batch"])
        .current_dir(repo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input: String = ids.iter().map(|id| format!("{id}\n")).collect();
    let stdin = ch.stdin.take().unwrap();
    // The input is written on its own thread: git writes the objects while it reads, and a full stdout pipe would
    // stop it before it reads the rest.
    let writer = std::thread::spawn(move || write_stdin(stdin, input.as_bytes()));
    let o = ch.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(o.status.success(), "cat-file --batch: {}", err_of(&o));
    let (mut rest, mut out) = (&o.stdout[..], Vec::new());
    for id in ids {
        let nl = rest.iter().position(|b| *b == b'\n').unwrap_or_else(|| panic!("cat-file --batch: no header for {id}"));
        let header = std::str::from_utf8(&rest[..nl]).unwrap();
        let size: usize = match header.split(' ').collect::<Vec<_>>()[..] {
            [h, t, n] if h == *id && t == kind => n.parse().unwrap(),
            _ => panic!("cat-file --batch: {header:?} for the {kind} {id}"),
        };
        out.push(rest[nl + 1..nl + 1 + size].to_vec());
        assert_eq!(rest[nl + 1 + size], b'\n', "cat-file --batch: {id}");
        rest = &rest[nl + 2 + size..];
    }
    assert!(rest.is_empty(), "cat-file --batch: more output than objects");
    out
}

/// The content markers: the text of a message. S-C2: the sync worktree and its index hold paths with host and member
/// names by design (they are the synced tree), so its index is scanned for these only.
const CONTENT: [&str; 2] = [SUBJ, BODY];

/// The git folder of `repo`: `repo/.git` for a checkout, `repo` for a bare repository.
fn git_dir(repo: &Path) -> PathBuf {
    let g = repo.join(".git");
    if g.is_dir() {
        g
    } else {
        repo.to_path_buf()
    }
}

/// FX-26 re-plan review round 1 F6: each entry under `root` (`root` among them, links not followed). No walk error is
/// dropped: an entry or a folder that cannot be read fails the `what` (`scan` or `sweep`) with its path. A `root`
/// that does not exist gives no entry.
fn walk(root: &Path, what: &str) -> Vec<walkdir::DirEntry> {
    match std::fs::symlink_metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("{}: the {what} cannot read it ({e})", root.display()),
        Ok(_) => {}
    }
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .map(|e| e.unwrap_or_else(|err| panic!("{}: the {what} cannot read it ({err})", err.path().unwrap_or(root).display())))
        .collect()
}

/// F6: the bytes of the file `path`; a read error fails the `what` with the path.
fn read_file(path: &Path, what: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{}: the {what} cannot read it ({e})", path.display()))
}

/// Each file of `paths` that exists, and each file under each folder of `paths` (links not followed): its path below
/// the scanned path, then its bytes, scanned for `markers`. Returns the count of files read and the findings. A path
/// that does not exist is skipped; any other read or walk error fails the scan with its path (F6).
fn files_findings(paths: &[PathBuf], markers: &[&str]) -> (usize, Vec<String>) {
    let (mut n, mut found) = (0, Vec::new());
    for root in paths {
        for e in walk(root, "scan") {
            if !e.file_type().is_file() {
                continue;
            }
            let mut bytes = e.path().strip_prefix(root).unwrap().as_os_str().as_encoded_bytes().to_vec();
            bytes.push(b'\n');
            bytes.extend(read_file(e.path(), "scan"));
            n += 1;
            found.extend(text_findings(&e.path().display().to_string(), &bytes, markers));
        }
    }
    (n, found)
}

/// S-C2 (MS-22 review F3): the reflogs of `repo` (`logs/**`) and the admin files of each of its linked worktrees
/// (`worktrees/<name>/**`, its reflogs among them), for every marker, but the index of a linked worktree for the
/// [`CONTENT`] markers only. Returns what it read (MS-22 review R2 F-B) and the findings.
fn git_meta_findings(repo: &Path) -> (GitMeta, Vec<String>) {
    let gd = git_dir(repo);
    let (logs, mut found) = files_findings(&[gd.join("logs")], &MARKERS);
    let mut read = GitMeta { logs, admins: 0, indexes: 0 };
    let admins = gd.join("worktrees");
    let rd = match std::fs::read_dir(&admins) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (read, found),
        r => r.unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", admins.display())),
    };
    for w in rd.map(|e| e.unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", admins.display())).path()) {
        read.admins += 1;
        let index = w.join("index");
        if index.is_file() {
            read.indexes += 1;
            found.extend(text_findings(&index.display().to_string(), &read_file(&index, "scan"), &CONTENT));
        }
        // F6: no walk error of the admin folder is dropped.
        let rest: Vec<PathBuf> =
            walk(&w, "scan").into_iter().filter(|e| e.file_type().is_file() && e.path() != index).map(|e| e.into_path()).collect();
        found.extend(files_findings(&rest, &MARKERS).1);
    }
    (read, found)
}

/// What [`git_meta_findings`] read: the files under `logs/`, the linked-worktree admin folders, and their index files.
#[derive(Debug, PartialEq)]
struct GitMeta {
    logs: usize,
    admins: usize,
    indexes: usize,
}

/// Every ref name that `git for-each-ref` lists from the worktree (or bare repository) `dir`, its per-worktree refs
/// among them, and the ref that its `HEAD` names (MS-22 review F3), scanned for every marker. A detached `HEAD` names
/// none. Returns the count of refs that `for-each-ref` listed and the findings.
fn ref_findings(dir: &Path) -> (usize, Vec<String>) {
    let refs = git(dir, &["for-each-ref", "--format=%(refname)"]);
    let mut found: Vec<String> = refs.lines().flat_map(|r| text_findings(&format!("ref {r}"), r.as_bytes(), &MARKERS)).collect();
    let o = git_cmd().args(["symbolic-ref", "-q", "HEAD"]).current_dir(dir).output().unwrap();
    let head = out_of(&o);
    found.extend(text_findings(&format!("HEAD {}", head.trim_end()), head.as_bytes(), &MARKERS));
    (refs.lines().count(), found)
}

/// The usage store at `db`: the row count over all tables, and the findings of every text or blob value of every
/// table and of the raw bytes of `db` and of `<db>-wal` when it exists. An absent file is `(0, [])`. FX-26 re-plan
/// review round 2 F4: any other read error, of the files or of the database, fails the scan with the path.
fn usage_findings(db: &Path) -> (usize, Vec<String>) {
    let absent = |p: &Path| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if absent(db) {
        return (0, vec![]);
    }
    let what = db.display().to_string();
    let raw = read_file(db, "scan");
    let cannot = |e: rusqlite::Error| -> ! { panic!("{what}: the scan cannot read it ({e})") };
    let mut found = Vec::new();
    let mut rows = 0;
    {
        let c = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap_or_else(|e| cannot(e));
        let tables: Vec<String> = c
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap_or_else(|e| cannot(e))
            .query_map([], |r| r.get(0))
            .unwrap_or_else(|e| cannot(e))
            .map(|r| r.unwrap_or_else(|e| cannot(e)))
            .collect();
        for t in tables {
            let mut st = c.prepare(&format!("SELECT * FROM \"{}\"", t.replace('"', "\"\""))).unwrap_or_else(|e| cannot(e));
            let n = st.column_count();
            let mut q = st.query([]).unwrap_or_else(|e| cannot(e));
            while let Some(r) = q.next().unwrap_or_else(|e| cannot(e)) {
                rows += 1;
                for i in 0..n {
                    let bytes = match r.get_ref(i).unwrap_or_else(|e| cannot(e)) {
                        rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => b,
                        _ => continue,
                    };
                    for f in text_findings(&format!("{what} table {t}"), bytes, &MARKERS) {
                        if !found.contains(&f) {
                            found.push(f);
                        }
                    }
                }
            }
        }
    }
    found.extend(text_findings(&what, &raw, &MARKERS));
    let wal = PathBuf::from(format!("{what}-wal"));
    if !absent(&wal) {
        found.extend(text_findings(&wal.display().to_string(), &read_file(&wal, "scan"), &MARKERS));
    }
    (rows, found)
}

/// One machine that [`sweep_machine`] reads: its label in a finding, its own member names (M§6, `workspace.json`), its own hosts
/// (S§7.5, the keys of `state.json`), whether it synced (then each of its stores must be there), whether the walk
/// expects its `errors.log` (FX-26 review F5: a walk that sets `false` names why in a comment). FX-26 R3-1:
/// `folders` names each folder kind that the walk knows holds a file on this machine (the maildir folder of each
/// member that the walk delivered to, the outbox or `refused/` when a message waits there, each `sess-*` folder that
/// the walk made, and `results/` when the walk wrote a result); the sweep must read a file in each.
struct Scanned<'a> {
    label: &'a str,
    h: &'a Harness,
    own_names: Vec<&'a str>,
    own_hosts: Vec<String>,
    synced: bool,
    errors_log: bool,
    folders: Vec<PathBuf>,
}

/// The session logs `<root>/sess-*/session.log` of `h` that exist. FX-26 re-plan review round 2 F4: a home that cannot
/// be listed, or a `session.log` path that cannot be looked up (other than a missing one), fails the scan with its path.
fn session_logs(h: &Harness) -> Vec<PathBuf> {
    let root = h.root();
    let cannot = |p: &Path, e: std::io::Error| -> ! { panic!("{}: the scan cannot read it ({e})", p.display()) };
    let mut logs = Vec::new();
    for e in std::fs::read_dir(root).unwrap_or_else(|e| cannot(root, e)) {
        let e = e.unwrap_or_else(|e| cannot(root, e));
        if !e.file_name().to_string_lossy().starts_with("sess-") || e.file_type().unwrap_or_else(|err| cannot(&e.path(), err)).is_file() {
            continue;
        }
        let log = e.path().join("session.log");
        match std::fs::metadata(&log) {
            Ok(m) if m.is_file() => logs.push(log),
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => cannot(&log, err),
        }
    }
    logs.sort();
    logs
}

/// The markers that occur in `bytes`.
fn markers_in(bytes: &[u8]) -> Vec<&'static str> {
    let text = searchable(bytes);
    MARKERS.iter().copied().filter(|m| has_marker(&text, m)).collect()
}

/// The markers that occur in the file `path`. FX-26 re-plan review round 1 F6: a file that cannot be read fails the
/// sweep, and the failure names the file.
fn file_markers(path: &Path) -> Vec<&'static str> {
    markers_in(&read_file(path, "sweep"))
}

/// F7: the markers in the name of the entry `e` and, for a link, in its target.
fn name_markers(e: &walkdir::DirEntry) -> Vec<&'static str> {
    let mut bytes = e.file_name().as_encoded_bytes().to_vec();
    if e.path_is_symlink() {
        let target = std::fs::read_link(e.path()).unwrap_or_else(|err| panic!("{}: the sweep cannot read it ({err})", e.path().display()));
        bytes.push(b'\n');
        bytes.extend(target.as_os_str().as_encoded_bytes());
    }
    markers_in(&bytes)
}

/// What [`marked_files`] found: each file whose bytes hold a marker, and each entry (file, folder or link) whose name
/// or link target holds one.
#[derive(Debug)]
struct Marked {
    files: Vec<(PathBuf, Vec<&'static str>)>,
    names: Vec<(PathBuf, Vec<&'static str>)>,
}

/// FX-26 review round 2 F-4: `rel` (a path below the swept root) is inside a git object store: under a folder
/// `objects` whose parent folder is `.git` (a checkout) or `<name>.git` (a bare repository). A folder `objects`
/// anywhere else is not left out.
fn in_object_store(rel: &Path) -> bool {
    let c: Vec<&OsStr> = rel.iter().collect();
    c.windows(3).any(|w| w[1] == "objects" && w[0].as_encoded_bytes().ends_with(b".git"))
}

/// Each file under `root` (links not followed; git object stores left out, as [`commit_findings`] reads every commit
/// and tag) that holds a marker: its path and the markers. FX-26 review round 2 F-4: the sweep read each file of
/// `known` (the files that the walk knows exist under `root`, at least one), so a sweep that reads nothing fails.
/// FX-26 R3-1: an entry or a folder that the walk cannot read fails the sweep with its path (no error is dropped), and
/// the sweep read at least one file in each folder of `dirs` (the folders that the walk knows hold a file).
/// FX-26 re-plan review round 1: a file that cannot be read fails the sweep with its path (F6); the name of each entry
/// below `root` (object stores among them) and the target of each link are checked for markers too (F7).
fn marked_files(root: &Path, known: &[PathBuf], dirs: &[PathBuf]) -> Marked {
    assert!(!known.is_empty(), "{}: no known file", root.display());
    let mut read = BTreeSet::new();
    let mut marked = Marked { files: Vec::new(), names: Vec::new() };
    for e in walk(root, "sweep") {
        if e.depth() > 0 {
            let hits = name_markers(&e);
            if !hits.is_empty() {
                marked.names.push((e.path().to_path_buf(), hits));
            }
        }
        if !e.file_type().is_file() || in_object_store(e.path().strip_prefix(root).unwrap()) {
            continue;
        }
        let hits = file_markers(e.path());
        read.insert(e.path().to_path_buf());
        if !hits.is_empty() {
            marked.files.push((e.into_path(), hits));
        }
    }
    for k in known {
        assert!(read.contains(k), "{}: the sweep of {} did not read it ({} files read)", k.display(), root.display(), read.len());
    }
    for d in dirs {
        assert!(read.iter().any(|p: &PathBuf| p.starts_with(d)), "{}: the sweep of {} read no file in it", d.display(), root.display());
    }
    marked
}

/// FX-26 review F5: the whole scratch home of `m`. Each file that holds a marker must be in the S-C2 allowed set: the
/// index of the sync worktree, a maildir file (`mail/<key>/{new,cur,tmp}/`), the outbox with `refused/`, `incoming/`,
/// `members.json`, the config inputs (`config.toml`, `team/team.toml`), `workspace.json` with its own member names
/// only, `state.json` with its own hosts only, and the results store `sess-*/results/`. Any other file is a finding.
/// FX-26 re-plan review round 1 F7: so is any file, folder or link whose name or link target holds a marker. FX-26
/// re-plan 2 a (author's call): there is no exception, also not inside the sync worktree folder. S§6.3 makes that
/// worktree with `--no-checkout` and zygo never checks a file out, so production writes no entry there.
fn sweep_machine(m: &Scanned) -> Vec<String> {
    let (h, s) = (m.h, sp(m.h));
    let maildir = mail_dir(&h.paths, WS_ID);
    let ws_json = h.store(WS_ID).dir().join("workspace.json");
    // The admin folder of the sync worktree: the `gitdir:` line of its `.git` file.
    let sync_index = std::fs::read_to_string(s.worktree.join(".git"))
        .ok()
        .and_then(|g| g.strip_prefix("gitdir: ").map(|d| PathBuf::from(d.trim_end()).join("index")));
    // FX-26 review round 2 F-4: the files that the walk knows exist in this home (`imported` is not among them: a
    // synced machine that never received mail has none).
    let mut known = vec![h.paths.config_file.clone()];
    if m.errors_log {
        known.push(h.store(WS_ID).dir().join("errors.log"));
    }
    if m.synced {
        known.extend([ws_json.clone(), s.state.clone(), s.identity.clone(), h.repo().join(".git/HEAD")]);
    }
    let mut found = Vec::new();
    let marked = marked_files(h.root(), &known, &m.folders);
    // F7: a name or a link target that holds a marker is a finding, anywhere in the home. FX-26 re-plan 2 a (author's
    // call): the sync worktree folder has no exception, as S§6.3 keeps it unchecked-out (`--no-checkout`).
    for (p, hits) in marked.names {
        found.push(format!("{} {} has a name or link target that holds {hits:?}", m.label, p.display()));
    }
    for (p, hits) in marked.files {
        // FX-26 re-plan review round 2 F2: `mail/outbox/` is allowed whole below (`s.outbox`), so this rule names
        // only `sync`.
        let in_maildir = p.strip_prefix(&maildir).ok().is_some_and(|rel| {
            let c: Vec<&OsStr> = rel.iter().collect();
            c.len() == 3 && c[0] != "sync" && ["new", "cur", "tmp"].iter().any(|d| c[1] == *d)
        });
        let in_results = p.strip_prefix(h.root()).ok().is_some_and(|rel| {
            let c: Vec<&OsStr> = rel.iter().collect();
            c.len() == 3 && c[0].to_string_lossy().starts_with("sess-") && c[1] == "results"
        });
        let allowed = in_maildir
            || in_results
            || sync_index.as_ref() == Some(&p)
            || p.starts_with(&s.outbox)
            || p.starts_with(&s.refused)
            || p.starts_with(&s.incoming)
            || p == s.members
            || p == h.paths.config_file
            || p == h.root().join("team/team.toml")
            || (p == ws_json && hits.iter().all(|x| m.own_names.contains(x)))
            || (p == s.state && hits.iter().all(|x| m.own_hosts.iter().any(|o| o == x)));
        if !allowed {
            found.push(format!("{} {} holds {hits:?} and is not in the S-C2 allowed set", m.label, p.display()));
        }
    }
    found
}

/// FX-26 review F5: the folder of the bare repository `r` with the seed clone that [`remote`] makes. Only a test input
/// may hold a marker there. FX-26 review round 2 F-5: that is the one file `seed/.zygo.toml`, which #25 commits in
/// the seed clone; no file of `bare.git/` (its object store left out) and no other file.
fn sweep_remote(r: &Remote) -> Vec<String> {
    let root = r.bare.parent().unwrap();
    let input = root.join("seed/.zygo.toml");
    let known = [r.bare.join("HEAD"), r.bare.join("config"), root.join("seed/README"), root.join("seed/.git/HEAD")];
    let marked = marked_files(root, &known, &[]);
    marked
        .names
        .into_iter()
        .map(|(p, hits)| format!("{} has a name or link target that holds {hits:?}", p.display()))
        .chain(
            marked.files.into_iter().filter(|(p, _)| *p != input).map(|(p, hits)| format!("{} holds {hits:?} and is not a test input", p.display())),
        )
        .collect()
}

/// FX-26 re-plan review round 2 F7: whether `p` (a file or a folder that a planted case just made unreadable) can still
/// be read. As root it can; then that case's assertion is skipped, and one line says why. CI
/// (`.github/workflows/ci.yml`) runs this test on a GitHub-hosted runner (`ubuntu-latest` only), whose user is not root
/// (the workflow calls `sudo apt-get`), so there every case runs. FX-26 re-plan 2 review round 1 F7: when the variable
/// `CI` is set and every case was skipped, `scanners_find_a_planted_marker` fails ([`PERMISSION_CASES_RUN`]), so a CI
/// that runs as root cannot pass it without this coverage.
fn still_readable(p: &Path) -> bool {
    let read = match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).is_ok(),
        _ => std::fs::File::open(p).is_ok(),
    };
    if read {
        println!("{}: still readable after its mode change (the tests run as root), so this case's assertion is skipped", p.display());
    }
    read
}

/// The permission cases ([`failure_at_mode`]) whose assertion ran, as the file or folder could not be read.
static PERMISSION_CASES_RUN: AtomicUsize = AtomicUsize::new(0);

/// F7: sets the mode of `p` to `mode`, runs `f` unless `p` stays readable ([`still_readable`]), sets the mode back to
/// `back`, and gives the panic message of `f`; `None` when `f` did not run. A run of `f` that does not fail panics with
/// `what`.
fn failure_at_mode<T>(p: &Path, mode: u32, back: u32, what: &str, f: impl FnOnce() -> T) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
    let r = (!still_readable(p)).then(|| {
        PERMISSION_CASES_RUN.fetch_add(1, Ordering::SeqCst);
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
    });
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(back)).unwrap();
    r.map(|r| match r {
        Ok(_) => panic!("{what}"),
        Err(e) => e.downcast::<String>().map(|s| *s).unwrap_or_default(),
    })
}

#[test] // author's call 6: each scanner reports a planted marker and passes the allowed form
fn scanners_find_a_planted_marker() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(text_findings("errors.log", b"x mail sync: outbox 01J: refused: ship_word\n", &MARKERS), Vec::<String>::new());
    assert_eq!(text_findings("errors.log", format!("x {HOST_B}\n").as_bytes(), &MARKERS), vec![format!("errors.log holds {HOST_B}")]);
    let ws = d.path().join("workspace.json");
    std::fs::write(&ws, serde_json::to_vec(&json!({"members": {ALICE: {"name": A_NAME}}, "panes": [{"name": A_NAME}]})).unwrap()).unwrap();
    assert!(workspace_findings(&ws, &[A_NAME]).is_empty());
    assert_eq!(workspace_findings(&ws, &[]).len(), 1); // one finding per marker, not per occurrence
    std::fs::write(&ws, serde_json::to_vec(&json!({"members": {ALICE: {"name": A_NAME}}, "x": B_NAME})).unwrap()).unwrap();
    assert_eq!(workspace_findings(&ws, &[A_NAME]), vec![format!("{} holds {B_NAME}", ws.display())]);
    let st = d.path().join("state.json");
    std::fs::write(&st, serde_json::to_vec(&json!({"pushed": {format!("registry/{HOST_A}.json"): "0".repeat(40)}, "pending": {}})).unwrap()).unwrap();
    assert!(state_findings(&st, &[HOST_A]).is_empty());
    assert_eq!(state_findings(&st, &[HOST_B]).len(), 1);
    let repo = d.path().join("r");
    git(d.path(), &["init", "-q", "--initial-branch=main", "r"]);
    let tree = git(&repo, &["write-tree"]);
    let c = git(&repo, &["commit-tree", &tree, "-m", &format!("{SUBJ} note")]);
    git(&repo, &["update-ref", &format!("refs/heads/zygo/{B_NAME}"), &c]);
    let (n, f) = commit_findings(&repo, &BTreeSet::new());
    assert_eq!(n, 1); // MS-22 review F4: the count of commits checked against S§6.5
    assert!(f.iter().any(|l| l.ends_with(&format!("holds {SUBJ}"))) && f.iter().any(|l| l.contains("message")), "{f:?}");
    let (n, f) = commit_findings(&repo, &BTreeSet::from([c.clone()]));
    assert_eq!((n, f.len()), (0, 1)); // a test commit is not checked; the marker stays a finding
                                      // MS-22 review F4: the count of refs read.
    assert_eq!(ref_findings(&repo), (1, vec![format!("ref refs/heads/zygo/{B_NAME} holds {B_NAME}")]));
    let db = d.path().join("usage.db");
    assert_eq!(usage_findings(&db), (0, vec![]));
    zygo_usage::Store::open(&db).unwrap().insert_trim(&zygo_usage::TrimRow { session: BODY.into(), ..Default::default() }).unwrap();
    let (rows, f) = usage_findings(&db);
    assert!(rows >= 1 && f.iter().any(|l| l.ends_with(&format!("holds {BODY}"))), "{rows} {f:?}");

    // MS-22 review F3: a reflog message, a tag object, a linked worktree whose index holds a path with a content
    // marker and a path with names, and a per-worktree ref.
    let r2 = d.path().join("r2");
    git(d.path(), &["init", "-q", "--initial-branch=main", "r2"]);
    std::fs::write(r2.join("f"), "x").unwrap();
    git(&r2, &["add", "f"]);
    git(&r2, &["commit", "-q", "-m", "zygo mail [skip ci]"]);
    let head = git(&r2, &["rev-parse", "HEAD"]);
    git(&r2, &["update-ref", "-m", &format!("{BODY} moved"), "refs/heads/main", &head]);
    git(&r2, &["tag", "-a", "-m", &format!("{SUBJ} tag"), "t1", &head]);
    let wt = d.path().join("wt");
    git(&r2, &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
    for name in [format!("{B_NAME}@{HOST_B}"), format!("{SUBJ}.json")] {
        std::fs::write(wt.join(&name), "x").unwrap();
        git(&wt, &["add", &name]);
    }
    git(&wt, &["update-ref", &format!("refs/worktree/{HOST_A}"), &head]);
    let (read, f) = git_meta_findings(&r2);
    assert!(read.logs >= 1, "{f:?}");
    assert_eq!((read.admins, read.indexes), (1, 1), "{f:?}"); // MS-22 review R2 F-B: the one linked worktree
    assert!(f.iter().any(|l| l.contains("/logs/") && l.ends_with(&format!("holds {BODY}"))), "{f:?}");
    assert!(f.iter().any(|l| l.ends_with(&format!("/index holds {SUBJ}"))), "{f:?}");
    assert!(!f.iter().any(|l| l.contains("/index holds ") && !l.ends_with(&format!("holds {SUBJ}"))), "{f:?}");
    let f = commit_findings(&r2, &BTreeSet::new()).1;
    assert!(f.iter().any(|l| l.contains(" tag ") && l.ends_with(&format!("holds {SUBJ}"))), "{f:?}");
    assert!(ref_findings(&wt).1.contains(&format!("ref refs/worktree/{HOST_A} holds {HOST_A}")));
    git(&r2, &["symbolic-ref", "HEAD", &format!("refs/heads/zygo/{HOST_B2}")]); // unborn: no ref lists it
    assert!(ref_findings(&r2).1.contains(&format!("HEAD refs/heads/zygo/{HOST_B2} holds {HOST_B2}")), "{:?}", ref_findings(&r2));
    // The sync files: each file of a folder is read, with its name; a path that is not there is skipped.
    std::fs::write(d.path().join("identity"), format!("x {B_NAME}\n")).unwrap();
    std::fs::create_dir_all(d.path().join("incoming")).unwrap();
    std::fs::write(d.path().join("incoming").join(format!("{HOST_B2}.json")), "x").unwrap();
    std::fs::write(d.path().join("imported"), format!("{SUBJ}\n")).unwrap();
    let (n, f) =
        files_findings(&[d.path().join("identity"), d.path().join("incoming"), d.path().join("imported"), d.path().join("absent")], &MARKERS);
    assert_eq!(n, 3);
    for m in [B_NAME, HOST_B2, SUBJ] {
        assert!(f.iter().any(|l| l.ends_with(&format!("holds {m}"))), "{m}: {f:?}");
    }

    // FX-26 review F5: the full-folder sweep passes the S-C2 set and reports any other file that holds a marker.
    let h = Harness::no_tmux();
    config(&h, HOST_A, "", "");
    let s = sp(&h);
    std::fs::create_dir_all(s.sync.join("incoming")).unwrap();
    std::fs::create_dir_all(mail_dir(&h.paths, WS_ID).join(ALICE).join("new")).unwrap();
    std::fs::write(mail_dir(&h.paths, WS_ID).join(ALICE).join("new").join("m.json"), SUBJ).unwrap();
    std::fs::write(s.incoming.join("m.json"), BODY).unwrap();
    std::fs::write(&s.state, format!("registry/{HOST_A}.json")).unwrap();
    // FX-26 review round 2 F-6: the allowed form at each boundary. `workspace.json` with its own member name only; the
    // index of the sync worktree (the `gitdir:` of its `.git` file); a file of a git object store, of a checkout and
    // of a bare repository; a file at the top of a results store.
    let put = |p: &Path, text: &str| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    let ws_json = h.store(WS_ID).dir().join("workspace.json");
    put(&ws_json, A_NAME);
    let git_dir = h.root().join("repo/.git");
    let admin = git_dir.join("worktrees/mail-sync");
    put(&s.worktree.join(".git"), &format!("gitdir: {}\n", admin.display()));
    put(&admin.join("index"), B_NAME);
    put(&git_dir.join("objects/ab/cdef"), HOST_B);
    put(&h.root().join("old.git/objects/pack/p.pack"), HOST_B2);
    let results = h.root().join("sess-x/results");
    put(&results.join("r.json"), SUBJ);
    // FX-26 re-plan 2 review round 3 F6: an allowed-side plant for each other allowance, so that a sweep without it
    // reports the plant: a maildir file in `cur/` and in `tmp/`, an outbox file, a `refused/` file, `members.json`,
    // `config.toml` (`config` writes its host, a marker) and `team/team.toml`.
    let alice_dir = mail_dir(&h.paths, WS_ID).join(ALICE);
    put(&alice_dir.join("cur/c.json"), BODY);
    put(&alice_dir.join("tmp/t.json"), HOST_B);
    put(&s.outbox.join("o.json"), B_NAME);
    put(&s.refused.join("r.json"), SUBJ);
    put(&s.members, HOST_B2);
    assert_eq!(file_markers(&h.paths.config_file), vec![HOST_A]);
    put(&h.root().join("team/team.toml"), HOST_R3);
    assert!(s.worktree.starts_with(h.root()), "{}", s.worktree.display());
    let m = Scanned {
        label: "X",
        h: &h,
        own_names: vec![A_NAME],
        own_hosts: vec![HOST_A.into()],
        synced: false,
        errors_log: false,
        folders: vec![mail_dir(&h.paths, WS_ID).join(ALICE).join("new"), s.incoming.clone(), h.root().join("sess-x"), results.clone()],
    };
    assert_eq!(sweep_machine(&m), Vec::<String>::new());
    // Outside the set, each is reported: the review F5 plants, then the FX-26 review round 2 F-6 plants at each
    // boundary (a foreign member name in the swept `workspace.json`, a file of `.git/` that is not the sync index, a
    // file deeper in `results/`, a file under folders named `objects` that are not a git object store).
    let planted = [
        (s.state.clone(), HOST_B), // not an own host
        (h.root().join("stray"), B_NAME),
        (mail_dir(&h.paths, WS_ID).join(ALICE).join("wake.json"), A_NAME), // not a maildir file
        (ws_json.clone(), B_NAME),
        (git_dir.join("COMMIT_EDITMSG"), SUBJ),
        (admin.join("HEAD"), HOST_A2),
        (results.join("deep/r.json"), BODY),
        (h.root().join("objects/o"), HOST_A3),
        (h.root().join("cache/objects/ab/cdef"), HOST_R1),
        (h.root().join("repo/objects/ab/cdef"), HOST_R2), // `objects` in a checkout's work tree, not in `.git/`
        // FX-26 re-plan review round 1 F7: a maildir file one level deeper; a file in the `new/` of `mail/sync/` (the
        // `c[0] != "sync"` rule); a sibling of `team/team.toml`.
        (mail_dir(&h.paths, WS_ID).join(ALICE).join("new/x/f"), HOST_B),
        (s.sync.join("new/f"), HOST_A2),
        (h.root().join("team/other.toml"), HOST_R3),
        // FX-26 re-plan review round 2 F2: one plant past each boundary of the maildir and results rules: a folder of
        // `mail/<key>/` that is not `new`, `cur` or `tmp`; a folder of `sess-x/` that is not `results`; a `results/`
        // whose parent is not a `sess-*` folder.
        (mail_dir(&h.paths, WS_ID).join(ALICE).join("other/f"), HOST_B),
        (h.root().join("sess-x/other/f"), SUBJ),
        (h.root().join("x/results/f"), BODY),
        // FX-26 re-plan 2 review round 3 F6: a marked file beside `config.toml`, in the config folder.
        (h.paths.config_file.with_file_name("other.toml"), HOST_R2),
    ];
    for (p, hit) in &planted {
        put(p, hit);
    }
    // FX-26 re-plan review round 1 F7: a marker in a file name, in a folder name and in a link target, each with no
    // marker in its bytes.
    let named_file = h.root().join(format!("note-{HOST_B}"));
    put(&named_file, "x");
    let named_dir = h.root().join(format!("dir-{HOST_A2}"));
    put(&named_dir.join("f"), "x");
    let link = h.root().join("ln");
    std::os::unix::fs::symlink(format!("/nonexistent/{HOST_A3}"), &link).unwrap();
    let named = [(named_file, HOST_B), (named_dir, HOST_A2), (link, HOST_A3)];
    // FX-26 re-plan 2 a (author's call): a marked name is a finding anywhere, also inside the sync worktree folder,
    // which S§6.3 keeps unchecked-out (`--no-checkout`), so production writes no entry there. Outside it: a
    // `<name>@<host>` folder. Inside it: the S§6.1 and S§7 path forms (`<name>@<host>/<ULID>.json`, where the finding
    // is the `<name>@<host>` folder, as a ULID holds no marker; `registry/<host>.json`; `ack/<host>.json`), a top folder
    // with `@` and a host that is not in the host form, each name of a deeper path, a name that is not of a synced form,
    // a name that holds a subject, and a registry file one folder deeper.
    let outside = h.root().join(format!("{B_NAME}@{HOST_B}"));
    put(&outside.join("f"), "x");
    let tree_dir = s.worktree.join(format!("{B_NAME}@{HOST_B}"));
    put(&tree_dir.join("01JQ0000000000000000000000.json"), "x");
    let registry = s.worktree.join(format!("registry/{HOST_B2}.json"));
    put(&registry, "x");
    let ack = s.worktree.join(format!("ack/{HOST_B2}.json"));
    put(&ack, "x");
    let bad_host = s.worktree.join(format!("x@{HOST_R1}!!"));
    put(&bad_host.join("f"), "x");
    let deep_dir = tree_dir.join(format!("dir-{HOST_A2}"));
    let deep_file = deep_dir.join(format!("note-{HOST_A3}.txt"));
    put(&deep_file, "x");
    let loose = s.worktree.join(format!("note-{HOST_A2}"));
    put(&loose, "x");
    let subject_name = tree_dir.join(format!("{SUBJ}.json"));
    put(&subject_name, "x");
    let deep_registry = s.worktree.join(format!("registry/x/{HOST_A}.json"));
    put(&deep_registry, "x");
    let tree_names = [
        (outside, vec![B_NAME, HOST_B]),
        (tree_dir, vec![B_NAME, HOST_B]),
        (registry, vec![HOST_B2]),
        (ack, vec![HOST_B2]),
        (bad_host, vec![HOST_R1]),
        (deep_dir, vec![HOST_A2]),
        (deep_file, vec![HOST_A3]),
        (loose, vec![HOST_A2]),
        (subject_name, vec![SUBJ]),
        (deep_registry, vec![HOST_A]),
    ];
    let f = sweep_machine(&m);
    assert_eq!(f.len(), planted.len() + named.len() + tree_names.len(), "{f:?}");
    for (p, hits) in &tree_names {
        assert!(f.contains(&format!("X {} has a name or link target that holds {hits:?}", p.display())), "{p:?}: {f:?}");
    }
    for (p, hit) in &planted {
        assert!(f.contains(&format!("X {} holds [{hit:?}] and is not in the S-C2 allowed set", p.display())), "{p:?}: {f:?}");
    }
    for (p, hit) in &named {
        assert!(f.contains(&format!("X {} has a name or link target that holds [{hit:?}]", p.display())), "{p:?}: {f:?}");
    }
    // FX-26 re-plan 2 review round 3 F6: own and foreign values together in `workspace.json` and in `state.json` are
    // reported (every hit must be own), so a rule that lets one own value pass the file fails here.
    let mixed = [
        (ws_json.clone(), format!("{A_NAME} {B_NAME}"), vec![A_NAME, B_NAME]),
        (s.state.clone(), format!("registry/{HOST_A}.json {HOST_B}"), vec![HOST_A, HOST_B]),
    ];
    for (p, text, _) in &mixed {
        put(p, text);
    }
    let f = sweep_machine(&m);
    assert_eq!(f.len(), planted.len() + named.len() + tree_names.len(), "{f:?}");
    for (p, _, hits) in &mixed {
        assert!(f.contains(&format!("X {} holds {hits:?} and is not in the S-C2 allowed set", p.display())), "{p:?}: {f:?}");
    }
    // FX-26 review round 2 F-4: a sweep that does not read a file the walk knows exists fails.
    let empty = d.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert!(std::panic::catch_unwind(|| marked_files(&empty, &[empty.join("absent")], &[])).is_err());
    // FX-26 R3-1: a sweep that reads no file in a folder that the walk knows holds one fails, and names that folder.
    let quiet = d.path().join("quiet");
    put(&quiet.join("f"), "x");
    std::fs::create_dir(quiet.join("new")).unwrap();
    let r = std::panic::catch_unwind(|| marked_files(&quiet, &[quiet.join("f")], &[quiet.join("new")]));
    let msg = r.expect_err("a known folder with no file read").downcast::<String>().map(|s| *s).unwrap_or_default();
    assert!(msg.contains(&format!("{}: the sweep of {} read no file in it", quiet.join("new").display(), quiet.display())), "{msg}");
    // FX-26 R3-1: a folder that the sweep cannot read fails it, and the failure names that folder (the walk error is
    // not dropped). The mode goes back to 0700 before the temp folder drops. FX-26 re-plan review round 2 F7: each
    // case below runs its assertion only when its file or folder is unreadable at that mode (not as root).
    let locked = h.root().join("locked");
    put(&locked.join("leak"), B_NAME);
    if let Some(msg) = failure_at_mode(&locked, 0o000, 0o700, "the sweep read past a folder it cannot read", || sweep_machine(&m)) {
        assert!(msg.contains(&format!("{}: the sweep cannot read it", locked.display())), "{msg}");
    }
    std::fs::remove_dir_all(&locked).unwrap();
    // FX-26 re-plan review round 1 F6: a regular file that the sweep cannot read fails it, and the failure names that
    // file. The mode goes back to 0600 before the file is removed.
    let sealed = h.root().join("sealed");
    put(&sealed, B_NAME);
    if let Some(msg) = failure_at_mode(&sealed, 0o000, 0o600, "the sweep read past a file it cannot read", || sweep_machine(&m)) {
        assert!(msg.contains(&format!("{}: the sweep cannot read it", sealed.display())), "{msg}");
    }
    std::fs::remove_file(&sealed).unwrap();
    // F6: `files_findings` drops no walk error either: a folder that it cannot read fails it, with its path.
    let closed = d.path().join("closed");
    put(&closed.join("f"), "x");
    if let Some(msg) = failure_at_mode(&closed, 0o000, 0o700, "files_findings read past a folder it cannot read", || {
        files_findings(std::slice::from_ref(&closed), &MARKERS)
    }) {
        assert!(msg.contains(&format!("{}: the scan cannot read it", closed.display())), "{msg}");
    }
    // F6: nor does `git_meta_findings`: a folder in a linked-worktree admin folder that it cannot read fails it.
    let shut = r2.join(".git/worktrees/wt/shut");
    put(&shut.join("f"), "x");
    if let Some(msg) = failure_at_mode(&shut, 0o000, 0o700, "git_meta_findings read past a folder it cannot read", || git_meta_findings(&r2)) {
        assert!(msg.contains(&format!("{}: the scan cannot read it", shut.display())), "{msg}");
    }
    std::fs::remove_dir_all(&shut).unwrap();
    // FX-26 re-plan review round 2 F4: every other read of the scan fails with the path too. `errors.log`: a file that
    // cannot be read, and a file that is not UTF-8; a missing one reads as empty (the scan asserts where one must be).
    let log = h.store(WS_ID).dir().join("errors.log");
    assert_eq!(errors(&h), "");
    put(&log, "x\n");
    if let Some(msg) = failure_at_mode(&log, 0o000, 0o600, "errors() read past an errors.log it cannot read", || errors(&h)) {
        assert!(msg.contains(&format!("{}: the scan cannot read it", log.display())), "{msg}");
    }
    std::fs::write(&log, [b'x', 0xff, b'\n']).unwrap();
    let msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| errors(&h)))
        .expect_err("errors() read an errors.log that is not UTF-8")
        .downcast::<String>()
        .map(|s| *s)
        .unwrap_or_default();
    assert!(msg.contains(&format!("{}: the scan cannot read it", log.display())), "{msg}");
    std::fs::remove_file(&log).unwrap();
    // `workspace.json`, `state.json` and the usage store that cannot be read.
    for (p, what) in [(&ws, "workspace_findings"), (&st, "state_findings"), (&db, "usage_findings")] {
        let f = || match what {
            "workspace_findings" => workspace_findings(p, &[]).len(),
            "state_findings" => state_findings(p, &[]).len(),
            _ => usage_findings(p).1.len(),
        };
        if let Some(msg) = failure_at_mode(p, 0o000, 0o600, &format!("{what} read past a file it cannot read"), f) {
            assert!(msg.contains(&format!("{}: the scan cannot read it", p.display())), "{what}: {msg}");
        }
    }
    // The session logs: a home whose entries cannot be listed, and a `sess-*` folder that cannot be read.
    let home_mode = {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(h.root()).unwrap().permissions().mode() & 0o7777
    };
    if let Some(msg) = failure_at_mode(h.root(), 0o300, home_mode, "session_logs read past a home it cannot list", || session_logs(&h)) {
        assert!(msg.contains(&format!("{}: the scan cannot read it", h.root().display())), "{msg}");
    }
    let sess = h.root().join("sess-shut");
    put(&sess.join("session.log"), "x");
    if let Some(msg) = failure_at_mode(&sess, 0o000, 0o700, "session_logs read past a sess-* folder it cannot read", || session_logs(&h)) {
        assert!(msg.contains(&format!("{}: the scan cannot read it", sess.join("session.log").display())), "{msg}");
    }
    std::fs::remove_dir_all(&sess).unwrap();
    // FX-26 review round 2 F-5: on a remote, only `seed/.zygo.toml` may hold a marker; the object store is left out.
    let r = remote();
    let root = r.bare.parent().unwrap();
    put(&root.join("seed/.zygo.toml"), HOST_R1);
    put(&r.bare.join("objects/zz/f"), HOST_R2);
    assert_eq!(sweep_remote(&r), Vec::<String>::new());
    let planted = [
        (root.join("seed/notes"), HOST_R1),
        (root.join("seed9/.zygo.toml"), HOST_R1), // a `.zygo.toml` of another clone
        (r.bare.join("description"), HOST_R3),    // a file of `bare.git/`
        (r.bare.join("hooks/x"), HOST_R3),
    ];
    for (p, hit) in &planted {
        put(p, hit);
    }
    let mut want: Vec<String> = planted.iter().map(|(p, hit)| format!("{} holds [{hit:?}] and is not a test input", p.display())).collect();
    // FX-26 re-plan review round 1 F7: a marker in a file name on a remote.
    let named = root.join(format!("seed/{HOST_R2}.txt"));
    put(&named, "x");
    want.push(format!("{} has a name or link target that holds [{HOST_R2:?}]", named.display()));
    let mut got = sweep_remote(&r);
    want.sort();
    got.sort();
    assert_eq!(got, want);
    // FX-26 re-plan 2 review round 1 F7: in CI (the variable `CI` set; read only) at least one permission case ran.
    if std::env::var_os("CI").is_some() {
        assert!(
            PERMISSION_CASES_RUN.load(Ordering::SeqCst) > 0,
            "CI is set and every permission case was skipped (the tests run as root), so the unreadable-path cases have no coverage"
        );
    }
}

// ---- The walks (S§19 #24): the real `zygo` binary with the plugin `zygo-mail`, three scratch homes on one `file://`
// bare repository, and the scanners above. PH-22: the in-process seams of the removed crate (clock, spawner, crash
// points, the public probe) are not in the binary, so a scenario part that needs one is not in a walk; the plugin's own
// tests (`plugins/zygo-mail/tests/`) hold it. One plugin open takes about 0.3 s here (the harness shares the
// precompiled plugins of `target/plugins-cwasm`), so each walk is split by scenario group, into tests of 10 s or less.

/// B's member key.
const BOB: &str = "kbbbbbbbb";
/// B's second member, named like A's member (#9).
const B_ALICE: &str = "kdddddddd";
/// #10: the other workspace state on the machine.
const OTHER_WS: &str = "fedcba9876543210";
/// The line of `crates/zygo/tests/mail_sync_cli.rs`, byte for byte.
const COLLISION: &str = "zygo: the mail host name is taken on the side branch by another identity. If that is another machine, set another [mail] host. If it is this workspace from before (a moved repository, a ws forget, a restored backup), run zygo mail sync --take-host.";
/// The S§7.5 twin line, byte for byte.
const TWIN: &str =
    "zygo: another workspace writes with this mail identity (copied state?); run zygo mail sync --new-identity here, and set another [mail] host";
/// The S§8.3 step 7 line of a side branch without `ZYGO-MAIL`.
const MARKER_LINE: &str = "zygo: the side branch is not a zygo mail branch";
/// The S§11 line of a `sync` branch that is not of the `zygo/` form.
const BAD_BRANCH: &str = "zygo: mail sync is off: sync in [mail.workspace.app] is not zygo/ and 1 to 32 of a-z, 0-9 and -";
/// The S§7.1 line of no `[mail] host`.
const NO_HOST: &str = "zygo: mail sync is off: no mail host; set host in [mail] of the user config";

/// A built-in AWS access key id pattern match, split so the source holds no key.
fn aws() -> String {
    ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()
}

/// [`git`] with `input` on stdin.
fn git_in(dir: &Path, args: &[&str], input: &[u8]) -> String {
    let mut ch = git_cmd().args(args).current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    write_stdin(ch.stdin.take().unwrap(), input);
    let o = ch.wait_with_output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", err_of(&o));
    out_of(&o).trim_end().to_string()
}

impl Remote {
    fn url(&self) -> String {
        format!("file://{}", self.bare.display())
    }
}

/// One machine: a scratch home whose `repo` is a clone of `r`, `git` linked into `bin`, the config of `host`, and the
/// workspace `app` (`WS_ID`), down, with a socket whose folder does not exist (so `forget` makes no tmux call) and the
/// one member `key` named `name`.
fn machine(r: &Remote, host: &str, key: &str, name: &str) -> Harness {
    let h = Harness::no_tmux();
    git(h.root(), &["clone", "-q", &r.url(), "repo"]);
    std::os::unix::fs::symlink(which::which("git").unwrap(), h.bin.join("git")).unwrap();
    config(&h, host, "", "");
    let sock = h.root().join("no-socket/s");
    h.seed(WS_ID, &mut |w| {
        w.phase = Phase::Down;
        w.tmux_socket = Some(sock.clone());
        w.members
            .insert(key.to_string(), MemberRecord { name: Some(name.to_string()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
    });
    h
}

/// `h.zygo(args, …)` in `cwd` with `ZYGO_WORKSPACE = WS_ID` and then `extra`; `input` fed to stdin (none: the null
/// device). After the run, no marketplace sync ran (`common::assert_no_marketplace_sync`, FX-23).
fn zygo_in(h: &Harness, cwd: &Path, args: &[&str], extra: &[(&str, &OsStr)], input: Option<&[u8]>) -> Output {
    let mut vars = vec![("ZYGO_WORKSPACE", OsStr::new(WS_ID))];
    vars.extend_from_slice(extra);
    let mut c = h.zygo(args, &vars);
    c.current_dir(cwd);
    let o = match input {
        None => c.output().unwrap(),
        Some(bytes) => {
            c.stdin(Stdio::piped());
            let mut child = c.spawn().unwrap();
            write_stdin(child.stdin.take().unwrap(), bytes);
            child.wait_with_output().unwrap()
        }
    };
    common::assert_no_marketplace_sync(h.root());
    o
}
fn zygo(h: &Harness, args: &[&str], input: Option<&[u8]>) -> Output {
    zygo_in(h, h.root(), args, &[], input)
}

/// `zygo mail sync <args>`; the caller asserts the exit code.
fn sync_bin(h: &Harness, args: &[&str]) -> Output {
    let mut a = vec!["mail", "sync"];
    a.extend_from_slice(args);
    zygo(h, &a, None)
}

/// One message from `from` (name, host) to `to` (name, host) with the subject `{SUBJ}-<n>` and `body`, written to the
/// outbox of `h` as a remote send writes it (`<ULID>.json` in `mail/outbox/`). Returns the ULID.
fn put_body(h: &Harness, from: (&str, &str), to: (&str, &str), n: u32, body: &str) -> String {
    put_msg(h, from, to, &format!("{SUBJ}-{n}"), body)
}
/// [`put_body`] with the subject `subject` as it is.
fn put_msg(h: &Harness, from: (&str, &str), to: (&str, &str), subject: &str, body: &str) -> String {
    let s = sp(h);
    let m = zygo_workspace::mail::Message::new(
        &format!("{}@{}", from.0, from.1),
        &format!("{}@{}", to.0, to.1),
        subject,
        body,
        std::time::SystemTime::now(),
    )
    .unwrap();
    for d in [&s.mail, &s.outbox] {
        zygo_workspace::mail::ensure_mail_dir(d).unwrap();
    }
    std::fs::write(s.outbox.join(format!("{}.json", m.id)), serde_json::to_vec(&m).unwrap()).unwrap();
    m.id
}
fn put(h: &Harness, from: (&str, &str), to: (&str, &str), n: u32) -> String {
    put_body(h, from, to, n, &format!("{BODY}-{n}"))
}

/// The files in `dir`; none when the folder does not exist.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

/// The sorted `<ULID>` names of the files in `mail/<key>/new/` of `h`; empty when the folder is missing.
fn new_ids(h: &Harness, key: &str) -> Vec<String> {
    files_in(&maildir(h, key, "new")).iter().map(|p| p.file_stem().unwrap().to_string_lossy().into_owned()).collect()
}
/// The maildir folder `mail/<key>/<sub>/` of `h` (`new` or `cur`).
fn maildir(h: &Harness, key: &str, sub: &str) -> PathBuf {
    mail_dir(&h.paths, WS_ID).join(key).join(sub)
}

/// The tip of `refs/heads/zygo/mail` of the bare repository.
fn tip(r: &Remote) -> String {
    git(&r.bare, &["rev-parse", "refs/heads/zygo/mail"])
}
/// The paths at the tip; empty when the branch does not exist.
fn tip_paths(r: &Remote) -> Vec<String> {
    let o = git_cmd().args(["ls-tree", "-r", "--name-only", "refs/heads/zygo/mail"]).current_dir(&r.bare).output().unwrap();
    if !o.status.success() {
        return Vec::new();
    }
    out_of(&o).lines().map(String::from).collect()
}
/// The bytes of `<tip>:<path>`; `None` when the path is absent at the tip.
fn tip_blob(r: &Remote, path: &str) -> Option<Vec<u8>> {
    let o = git_cmd().args(["cat-file", "blob", &format!("refs/heads/zygo/mail:{path}")]).current_dir(&r.bare).output().unwrap();
    o.status.success().then_some(o.stdout)
}
/// The ULIDs that `ack/<host>.json` at the tip lists.
fn acked(r: &Remote, host: &str) -> Vec<String> {
    let ack: Value =
        serde_json::from_slice(&tip_blob(r, &format!("ack/{host}.json")).unwrap_or_else(|| panic!("no ack/{host}.json at the tip"))).unwrap();
    ack["imported"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect()
}

/// A commit of `tree` on the tip of `refs/heads/zygo/mail` of `bare`, made the tip; returns its id (the caller puts it
/// in `made`).
fn test_commit(bare: &Path, tree: &str) -> String {
    let tip = git(bare, &["rev-parse", "refs/heads/zygo/mail"]);
    let c = git(bare, &["commit-tree", tree, "-p", &tip, "-m", "test commit"]);
    git(bare, &["update-ref", "refs/heads/zygo/mail", &c]);
    c
}

/// A test commit on the tip whose top-level folder `folder` (at the tip) also holds the `git mktree` lines `lines`;
/// returns its id.
fn add_entries(bare: &Path, folder: &str, lines: &[String]) -> String {
    let mut all = git(bare, &["ls-tree", &format!("refs/heads/zygo/mail:{folder}")]);
    for l in lines {
        all.push_str(&format!("\n{l}"));
    }
    let sub = git_in(bare, &["mktree", "--missing"], format!("{}\n", all.trim_start()).as_bytes());
    let top: Vec<String> = git(bare, &["ls-tree", "refs/heads/zygo/mail"])
        .lines()
        .map(|l| if l.ends_with(&format!("\t{folder}")) { format!("040000 tree {sub}\t{folder}") } else { l.to_string() })
        .collect();
    let tree = git_in(bare, &["mktree", "--missing"], format!("{}\n", top.join("\n")).as_bytes());
    test_commit(bare, &tree)
}

/// S§19 #12: six hostile entries in `bob-q7x@<host>/` on top of the tip: a link, a gitlink, a 9 MiB blob, a message
/// whose id is not its file's, a message to another name, and a file that is not JSON. Returns the six ids and the
/// commit id.
fn hostile(bare: &Path, host: &str) -> ([String; 6], String) {
    let ids: [String; 6] = std::array::from_fn(|i| format!("01KQ7X0000000000000000000{}", i + 1));
    let msg = |id: &str, to: &str| {
        serde_json::to_vec(&json!({"version": 1, "id": id, "from": format!("{A_NAME}@{HOST_A}"), "to": to,
            "sent_at": "2026-11-25T10:00:00Z", "subject": format!("{SUBJ}-h"), "body": format!("{BODY}-h")}))
        .unwrap()
    };
    let blob = |b: &[u8]| git_in(bare, &["hash-object", "-w", "--stdin"], b);
    let entries = [
        ("120000", "blob", blob(b"/etc/passwd")),
        ("160000", "commit", "0123456789abcdef0123456789abcdef01234567".to_string()),
        ("100644", "blob", blob(&vec![b' '; 9 * 1024 * 1024])),
        ("100644", "blob", blob(&msg("01KQ7X00000000000000000099", &format!("{B_NAME}@{host}")))),
        ("100644", "blob", blob(&msg(&ids[4], &format!("eve@{host}")))),
        ("100644", "blob", blob(b"{not json")),
    ];
    let lines: Vec<String> = entries.iter().zip(&ids).map(|((mode, kind, id), name)| format!("{mode} {kind} {id}\t{name}.json")).collect();
    (ids.clone(), add_entries(bare, &format!("{B_NAME}@{host}"), &lines))
}

/// S§19 #12, registry half: `registry/<HOST_R1>.json` with 257 names and `registry/<HOST_R2>.json` whose `host` is
/// `HOST_R3`, each of a valid form otherwise. Returns their blob ids and the commit id.
fn bad_registries(bare: &Path) -> (String, String, String) {
    let reg = |host: &str, members: Vec<String>| {
        serde_json::to_vec(&json!({"version": 1, "host": host, "identity": "0".repeat(32), "members": members})).unwrap()
    };
    let many = git_in(bare, &["hash-object", "-w", "--stdin"], &reg(HOST_R1, (0..257).map(|i| format!("{A_NAME}-{i:03}")).collect()));
    let other = git_in(bare, &["hash-object", "-w", "--stdin"], &reg(HOST_R3, vec![B_NAME.into()]));
    let c = add_entries(bare, "registry", &[format!("100644 blob {many}\t{HOST_R1}.json"), format!("100644 blob {other}\t{HOST_R2}.json")]);
    (many, other, c)
}

/// #2: the parts of the user repository that the sync must not change (S-G2).
#[derive(Debug, PartialEq)]
struct Snap {
    head: String,
    branches: String,
    status: String,
    index: Vec<u8>,
    fetch_head: Option<Vec<u8>>,
    packs: BTreeSet<String>,
    worktrees: String,
}
fn snap(root: &Path) -> Snap {
    let packs = std::fs::read_dir(root.join(".git/objects/pack"))
        .map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
        .unwrap_or_default();
    Snap {
        head: git(root, &["rev-parse", "HEAD"]),
        branches: git(root, &["for-each-ref", "refs/heads"]),
        status: git(root, &["status", "--porcelain"]),
        index: std::fs::read(root.join(".git/index")).unwrap(),
        fetch_head: std::fs::read(root.join(".git/FETCH_HEAD")).ok(),
        packs,
        worktrees: git(root, &["worktree", "list", "--porcelain"]),
    }
}

/// The entries of `git worktree list --porcelain` in `repo`.
fn worktrees(repo: &Path) -> Vec<String> {
    git(repo, &["worktree", "list", "--porcelain"]).split("\n\n").map(String::from).collect()
}

/// Each entry under `root` (`root` left out, links not followed, git object stores left out) with its kind and its
/// content: the bytes of a file, the target of a link, nothing for a folder. A read error fails with the path.
fn tree_state(root: &Path) -> BTreeMap<PathBuf, (char, Vec<u8>)> {
    let mut all = BTreeMap::new();
    for e in walk(root, "snapshot") {
        let rel = e.path().strip_prefix(root).unwrap();
        if e.depth() == 0 || in_object_store(rel) {
            continue;
        }
        let t = e.file_type();
        let v = if t.is_file() {
            ('f', read_file(e.path(), "snapshot"))
        } else if t.is_symlink() {
            let to = std::fs::read_link(e.path()).unwrap_or_else(|err| panic!("{}: the snapshot cannot read it ({err})", e.path().display()));
            ('l', to.into_os_string().into_encoded_bytes())
        } else {
            ('d', Vec::new())
        };
        all.insert(e.path().to_path_buf(), v);
    }
    all
}

/// Each path that is new, changed (kind or content) or gone in `after` against `before`, sorted.
fn changed(before: &BTreeMap<PathBuf, (char, Vec<u8>)>, after: &BTreeMap<PathBuf, (char, Vec<u8>)>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = after.iter().filter(|(p, v)| before.get(*p) != Some(*v)).map(|(p, _)| p.clone()).collect();
    out.extend(before.keys().filter(|p| !after.contains_key(*p)).cloned());
    out.sort();
    out
}

/// The tip of the zygo branch ref of `repo` (`refs/heads/zygo/mail` in a bare repository,
/// `refs/remotes/origin/zygo/mail` in a checkout); `None` when the ref does not exist.
fn zygo_ref(repo: &Path, bare: bool) -> Option<String> {
    let name = if bare { "refs/heads/zygo/mail" } else { "refs/remotes/origin/zygo/mail" };
    let o = git_cmd().args(["rev-parse", "--verify", "-q", name]).current_dir(repo).output().unwrap();
    o.status.success().then(|| out_of(&o).trim_end().to_string())
}

/// The sync files of `h` that hold text: the imported log, the identity, the last start and the incoming folder.
fn sync_files(h: &Harness) -> Vec<PathBuf> {
    let s = sp(h);
    vec![s.imported, s.identity, s.last_start, s.incoming]
}

/// One machine of a [`Walk`]: its label, its home, its member key, the member names it owns (M§6), its current host,
/// and whether it has synced (then each of its stores must be there).
struct Machine {
    label: &'static str,
    h: Harness,
    key: &'static str,
    names: Vec<&'static str>,
    host: String,
    synced: bool,
}

/// The driver of a walk (the node W1 `walk_helper`; the walks of W2 use it too): one bare repository, its machines
/// and the commits that the test made. `findings` is the scan of S§19 #24; a walk ends with `finish`, which asserts it
/// finds nothing.
struct Walk {
    r: Remote,
    made: BTreeSet<String>,
    ms: Vec<Machine>,
    /// Findings of a state that a later pass clears (`last_error`, the twin line), read in the middle of a walk.
    mid: Vec<String>,
}

/// A walk on a new bare repository with the machines `(label, host, member key, member name)`, each a [`machine`].
fn walk_helper(machines: &[(&'static str, &str, &'static str, &'static str)]) -> Walk {
    let r = remote();
    let made = BTreeSet::from([git(&r.bare, &["rev-parse", "refs/heads/main"])]);
    let ms = machines
        .iter()
        .map(|(label, host, key, name)| Machine {
            label,
            h: machine(&r, host, key, name),
            key,
            names: vec![name],
            host: host.to_string(),
            synced: false,
        })
        .collect();
    Walk { r, made, ms, mid: Vec::new() }
}

const A: usize = 0;
const B: usize = 1;
const C: usize = 2;
const D: usize = 0; // the only machine of the #7 walk
const E: usize = 2; // the third machine of the branch walk

impl Walk {
    fn h(&self, i: usize) -> &Harness {
        &self.ms[i].h
    }
    /// The (name, host) of the first member of machine `i`.
    fn who(&self, i: usize) -> (&'static str, String) {
        (self.ms[i].names[0], self.ms[i].host.clone())
    }
    /// A message from machine `from` to the member `to_name` at `to_host`, in the outbox of `from`.
    fn put(&self, from: usize, to_name: &str, to_host: &str, n: u32) -> String {
        let (name, host) = self.who(from);
        put(self.h(from), (name, &host), (to_name, to_host), n)
    }
    /// `zygo mail sync` on machine `i`, which must exit 0; the stdout. The machine counts as synced.
    fn sync(&mut self, i: usize) -> String {
        let o = sync_bin(self.h(i), &[]);
        assert_eq!(o.status.code(), Some(0), "{}: {}", self.ms[i].label, err_of(&o));
        self.ms[i].synced = true;
        out_of(&o)
    }
    /// S§7.5 own hosts of machine `i`: its current host, then each other host whose ack at the tip holds its identity.
    fn own_hosts(&self, i: usize) -> Vec<String> {
        let m = &self.ms[i];
        let mut own = vec![m.host.clone()];
        let Ok(id) = std::fs::read_to_string(sp(&m.h).identity) else { return own };
        for p in tip_paths(&self.r) {
            let Some(k) = p.strip_prefix("ack/").and_then(|x| x.strip_suffix(".json")) else { continue };
            let ack: Value = serde_json::from_slice(&tip_blob(&self.r, &p).unwrap()).unwrap();
            if k != m.host && ack["identity"].as_str() == Some(id.trim_end()) {
                own.push(k.to_string());
            }
        }
        own
    }
    /// The folders of machine `i` that hold a file: each file kind that the sweep must read.
    fn folders(&self, i: usize) -> Vec<PathBuf> {
        let (h, s) = (&self.ms[i].h, sp(&self.ms[i].h));
        let mut dirs = vec![s.refused.clone(), s.outbox.clone()];
        for key in [self.ms[i].key, B_ALICE] {
            dirs.extend([maildir(h, key, "new"), maildir(h, key, "cur")]);
        }
        dirs.retain(|d| !files_in(d).is_empty());
        dirs
    }
    /// The scan of S§19 #24: for each machine `errors.log`, `workspace.json`, `state.json`, the refs of the sync
    /// worktree, the sync files, each session log, the usage store and the whole home; for each bare repository and
    /// each machine repository every commit and tag, every ref name, the reflogs and the linked-worktree admin files.
    /// A synced machine must have each store; every zygo commit has the S§6.5 message and identity.
    fn findings(&self) -> Vec<String> {
        let mut found = self.mid.clone();
        for (i, m) in self.ms.iter().enumerate() {
            let (h, s) = (&m.h, sp(&m.h));
            found.extend(text_findings(&format!("{} errors.log", m.label), errors(h).as_bytes(), &MARKERS));
            let ws = h.store(WS_ID).dir().join("workspace.json");
            assert!(!m.synced || ws.is_file(), "{}: no workspace.json", m.label);
            if ws.is_file() {
                found.extend(workspace_findings(&ws, &m.names));
            }
            assert!(!m.synced || s.state.is_file(), "{}: no state.json", m.label);
            let own = self.own_hosts(i);
            let own_refs: Vec<&str> = own.iter().map(String::as_str).collect();
            if s.state.is_file() {
                found.extend(state_findings(&s.state, &own_refs));
            }
            assert!(!m.synced || s.worktree.is_dir(), "{}: no sync worktree", m.label);
            if s.worktree.is_dir() {
                let (refs, f) = ref_findings(&s.worktree);
                assert!(refs >= 1, "{}: no ref read", s.worktree.display());
                found.extend(f);
            }
            let (n, f) = files_findings(&sync_files(h), &MARKERS);
            assert!(!m.synced || n >= 1, "{}: no sync file read", m.label);
            found.extend(f);
            found.extend(files_findings(&session_logs(h), &MARKERS).1);
            found.extend(usage_findings(&h.paths.usage_db).1);
            let errors_log = h.store(WS_ID).dir().join("errors.log").is_file();
            found.extend(sweep_machine(&Scanned {
                label: m.label,
                h,
                own_names: m.names.clone(),
                own_hosts: own,
                synced: m.synced,
                errors_log,
                folders: self.folders(i),
            }));
        }
        found.extend(sweep_remote(&self.r));
        let repos = std::iter::once((self.r.bare.clone(), true, false)).chain(self.ms.iter().map(|m| (m.h.repo(), false, m.synced)));
        for (repo, bare, synced) in repos {
            let (checked, f) = commit_findings(&repo, &self.made);
            let tip = zygo_ref(&repo, bare);
            assert!(!synced || tip.is_some(), "{}: no zygo branch fetched", repo.display());
            if tip.is_some_and(|t| !self.made.contains(&t)) {
                assert!(checked >= 1, "{}: no zygo commit checked", repo.display());
            }
            found.extend(f);
            let (refs, f) = ref_findings(&repo);
            assert!(refs >= 1, "{}: no ref read", repo.display());
            found.extend(f);
            let (read, f) = git_meta_findings(&repo);
            assert!(bare || read.logs >= 1, "{}: no reflog", repo.display());
            if synced {
                assert!(read.admins >= 1 && read.indexes >= 1, "{}: {read:?}", repo.display());
            }
            found.extend(f);
        }
        found
    }
    /// The end of a walk: the scan finds nothing.
    fn finish(self) {
        assert_eq!(self.findings(), Vec::<String>::new());
    }
}

/// The state of `h` (`mail/sync/state.json`).
fn state_of(h: &Harness) -> Value {
    serde_json::from_slice(&std::fs::read(sp(h).state).unwrap()).unwrap()
}

/// The line of `errors.log` of `h` that ends with `tail`.
fn logged(h: &Harness, tail: &str) {
    assert!(errors(h).lines().any(|l| l.ends_with(tail)), "no errors.log line ends with {tail:?}: {}", errors(h));
}

#[test] // S§19 #24 (walk 1, part 1): after #1 (normal), #2 (user repository untouched), #20 (forget and drop host) and #26
fn no_mail_content_after_the_sync_scenarios_normal() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    // #2: `gc.auto = 1` in each user checkout, and its state before the first sync.
    for i in [A, B] {
        git(&w.h(i).repo(), &["config", "gc.auto", "1"]);
    }
    let before = [snap(&w.h(A).repo()), snap(&w.h(B).repo())];
    // #1: A and B read each other's registry, then A pushes two messages and B imports them.
    for i in [B, A, B] {
        w.sync(i);
    }
    let (id1, id2) = (w.put(A, B_NAME, HOST_B, 1), w.put(A, B_NAME, HOST_B, 2));
    let o = w.sync(A);
    assert!(o.ends_with("zygo: mail sync: 2 sent, 0 delivered\n"), "{o}");
    let o = w.sync(B);
    assert!(o.ends_with("zygo: mail sync: 0 sent, 2 delivered\n"), "{o}");
    for id in [&id1, &id2] {
        let got = std::fs::read(maildir(w.h(B), BOB, "new").join(format!("{id}.json"))).unwrap();
        let msg: Value = serde_json::from_slice(&got).unwrap();
        assert_eq!((&msg["from"], &msg["to"]), (&json!(format!("{A_NAME}@{HOST_A}")), &json!(format!("{B_NAME}@{HOST_B}"))), "{msg}");
        assert_eq!(Some(got), tip_blob(&w.r, &format!("{B_NAME}@{HOST_B}/{id}.json")));
    }
    let ack = acked(&w.r, HOST_B);
    assert!(ack.contains(&id1) && ack.contains(&id2), "{ack:?}");
    // #2: `HEAD`, the branch list, the status, the index, `FETCH_HEAD` and the packs of each user checkout are as
    // before; no `gc.log`; the worktree list is as before plus one detached sync worktree.
    for (i, s0) in [A, B].into_iter().zip(before) {
        let (h, s) = (w.h(i), snap(&w.h(i).repo()));
        assert_eq!((&s.head, &s.branches, &s.status), (&s0.head, &s0.branches, &s0.status), "{}", h.root().display());
        assert_eq!(s.index, s0.index, "{}", h.root().display());
        assert_eq!(s.fetch_head, s0.fetch_head, "{}", h.root().display());
        assert_eq!(s.packs, s0.packs, "{}", h.root().display());
        assert!(!h.repo().join(".git/gc.log").exists(), "{}", h.root().display());
        let added = s.worktrees.strip_prefix(&s0.worktrees).unwrap();
        let blocks: Vec<&str> = added.split("\n\n").map(str::trim).filter(|b| !b.is_empty()).collect();
        assert_eq!(blocks.len(), 1, "{added}");
        assert!(blocks[0].starts_with(&format!("worktree {}\n", sp(h).worktree.display())), "{added}");
        assert!(blocks[0].lines().any(|l| l == "detached"), "{added}");
    }
    // #20: `ws forget` with two unsent messages asks and "n" keeps everything; `--drop-host` counts, asks, "n" deletes
    // nothing and `--yes` deletes.
    w.put(A, B_NAME, HOST_B, 17);
    w.put(A, B_NAME, HOST_B, 18);
    let prompt = "zygo: 2 unsent messages and 0 refused messages will be deleted. Forget the workspace? [y/N]";
    let o = zygo(w.h(A), &["ws", "forget", "app"], Some(b"n\n"));
    assert_eq!((o.status.code(), out_of(&o), err_of(&o)), (Some(0), "zygo: app not forgotten\n".into(), format!("{prompt} ")));
    w.sync(A);
    // Four files at the tip for B's host; the two that B acknowledged do not count as waiting.
    let at_tip = tip_paths(&w.r).iter().filter(|p| p.starts_with(&format!("{B_NAME}@{HOST_B}/"))).count();
    let waiting = 2;
    assert_eq!(at_tip, 4);
    let ask = format!("zygo: {waiting} messages wait for host {HOST_B}; they will be deleted. Delete them? [y/N]");
    let before = tip_paths(&w.r);
    let o = zygo(w.h(A), &["mail", "sync", "--drop-host", HOST_B], Some(b"n\n"));
    assert_eq!((o.status.code(), out_of(&o), err_of(&o)), (Some(0), format!("zygo: host {HOST_B} not dropped\n"), format!("{ask} ")));
    assert_eq!(tip_paths(&w.r), before);
    let o = zygo(w.h(A), &["mail", "sync", "--drop-host", HOST_B, "--yes"], None);
    assert_eq!(
        (o.status.code(), out_of(&o), err_of(&o)),
        (Some(0), format!("zygo: host {HOST_B} dropped; {waiting} messages deleted\n"), format!("{ask} y (--yes)\n"))
    );
    let after = tip_paths(&w.r);
    assert!(after.iter().all(|p| !p.starts_with(&format!("{B_NAME}@{HOST_B}/")) && *p != format!("registry/{HOST_B}.json")), "{after:?}");
    assert!(after.contains(&format!("registry/{HOST_A}.json")));
    // #26: another worktree of A's checkout, beside its own and the sync worktree; `ws forget` answered yes.
    w.put(A, B_NAME, HOST_B, 24);
    w.put(A, B_NAME, HOST_B, 25);
    git(&w.h(A).repo(), &["worktree", "add", "-q", "-b", "other", w.h(A).root().join("other").to_str().unwrap()]);
    let wt_before = worktrees(&w.h(A).repo());
    let is_sync = |e: &String| e.starts_with(&format!("worktree {}\n", sp(w.h(A)).worktree.display()));
    assert_eq!((wt_before.len(), wt_before.iter().filter(|e| is_sync(e)).count()), (3, 1), "{wt_before:?}");
    let o = zygo(w.h(A), &["ws", "forget", "app"], Some(b"y\n"));
    assert_eq!((o.status.code(), out_of(&o), err_of(&o)), (Some(0), "zygo: forgot app\n".into(), format!("{prompt} ")));
    assert!(std::fs::symlink_metadata(w.h(A).store(WS_ID).dir()).is_err());
    let want: Vec<String> = wt_before.iter().filter(|e| !is_sync(e)).cloned().collect();
    assert_eq!(worktrees(&w.h(A).repo()), want);
    assert_eq!(want.len(), 2);
    w.ms[A].synced = false; // the forget removed its stores
    w.finish();
}

/// `zygo mail send <to> --subject <subject> -` from the member of `pane` with `body` on stdin.
fn cli_send(h: &Harness, pane: &str, to: &str, subject: &str, body: &str) -> Output {
    zygo_in(h, h.root(), &["mail", "send", to, "--subject", subject, "-"], &[("ZYGO_PANE", OsStr::new(pane))], Some(body.as_bytes()))
}

/// The usage row (author's call 5): `zygo hook trim` on a long output that holds every marker, in a session of `h`.
fn usage_row(h: &Harness) {
    let sd = SessionDir::new(h.root().join("sess-u"));
    sd.create().unwrap();
    SessionView {
        session: "u".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        results: true,
        trim_threshold_bytes: 16384,
        head_lines: 60,
        tail_lines: 20,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    drop(zygo_usage::Store::open(&h.paths.usage_db).unwrap()); // the database as the launcher leaves it
                                                               // Each line numbered, so the shaper counts no repeated lines and the size trim stores the output.
    let stdout: String =
        (0..400).map(|i| format!("{i:03} {SUBJ}-u {BODY}-u {A_NAME}@{HOST_A} {B_NAME}@{HOST_B} {}\n", MARKERS[6..].join(" "))).collect();
    let event = json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_input": {"command": format!("zygo mail read --name {B_NAME}")},
        "tool_response": {"stdout": stdout, "stderr": "", "interrupted": false, "isImage": false, "noOutputExpected": false}});
    let mut trim = h.zygo(&["hook", "trim"], &[("ZYGO_SESSION_DIR", sd.root.as_os_str())]);
    trim.stdin(Stdio::piped());
    let mut child = trim.spawn().unwrap();
    write_stdin(child.stdin.take().unwrap(), &serde_json::to_vec(&event).unwrap());
    let o = child.wait_with_output().unwrap();
    common::assert_no_marketplace_sync(h.root());
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    assert!(out_of(&o).contains("[zygo trimmed this output:"), "{} {}", out_of(&o), err_of(&o));
    assert!(usage_findings(&h.paths.usage_db).0 >= 1, "the trim hook wrote no usage row");
}

#[test] // S§19 #24 (walk 1, part 2): after #4 (secret at send and at the pass), #6 (the public check on a file URL) and a usage row
fn no_mail_content_after_the_sync_scenarios_secret() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    // #4: a send whose body holds a built-in AWS key pattern is refused at send with the pattern id, and nothing is
    // written to the outbox.
    let to = format!("{B_NAME}@{HOST_B}");
    let o = cli_send(w.h(A), ALICE, &to, &format!("{SUBJ}-3"), &format!("{BODY}-3 {}", aws()));
    assert_eq!((o.status.code(), out_of(&o)), (Some(1), String::new()), "{}", err_of(&o));
    assert_eq!(err_of(&o), "zygo: message not sent: it holds a secret (aws_access_key_id)\n");
    assert!(files_in(&sp(w.h(A)).outbox).is_empty());
    // #4: a message that is in the outbox when the pass runs moves to `outbox/refused/`, is not in the tip tree, its
    // `errors.log` line holds the ULID and the id and no body or address, and alice has a notice from `zygo`.
    let new4 = new_ids(w.h(A), ALICE);
    let i4 = put_body(w.h(A), (A_NAME, HOST_A), (B_NAME, HOST_B), 4, &format!("{BODY}-4 {}", aws()));
    w.sync(A);
    assert!(sp(w.h(A)).refused.join(format!("{i4}.json")).is_file());
    assert!(!tip_paths(&w.r).iter().any(|p| p.ends_with(&format!("/{i4}.json"))));
    logged(w.h(A), &format!("mail sync: outbox {i4}: refused: aws_access_key_id"));
    let added: Vec<String> = new_ids(w.h(A), ALICE).into_iter().filter(|id| !new4.contains(id)).collect();
    assert_eq!(added.len(), 1, "#4 adds exactly one file to alice's new/: {added:?}");
    let notice: Value = serde_json::from_slice(&std::fs::read(maildir(w.h(A), ALICE, "new").join(format!("{}.json", added[0]))).unwrap()).unwrap();
    assert_eq!((notice["from"].as_str(), notice["to"].as_str()), (Some("zygo"), Some(A_NAME)), "{notice}");
    assert_eq!(notice["subject"].as_str(), Some(format!("not sent: {i4}").as_str()), "{notice}");
    // #6: on a file URL the public check says `local`, so the sync runs and a later pass runs again.
    let st = state_of(w.h(A));
    assert_eq!(st["public"]["verdict"], "local", "{st}");
    w.put(A, B_NAME, HOST_B, 5);
    assert!(w.sync(A).ends_with("zygo: mail sync: 1 sent, 0 delivered\n"));
    w.sync(B);
    // The usage row: a hook that writes the usage store, with every marker in its input.
    usage_row(w.h(B));
    w.finish();
}

#[test] // S§19 #24 (walk 1, part 3): after #9 (collision and take-host)
fn no_mail_content_after_the_sync_scenarios_identity() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    // #9: B gets a second member `alice-q7x` (key `B_ALICE`), so a folder `alice-q7x@<HOST_A>/` is a candidate folder of
    // B once B owns `HOST_A`. Bob sends to `alice-q7x@<HOST_A>`; A delivers it and acknowledges it; then B takes
    // `HOST_A` and must not deliver it (S§7.6 `--take-host` keeps the ack's entries).
    w.h(B)
        .store(WS_ID)
        .update(Duration::from_secs(5), &mut |ws| {
            ws.members.insert(
                B_ALICE.to_string(),
                MemberRecord { name: Some(A_NAME.to_string()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) },
            );
            Ok(())
        })
        .unwrap();
    w.ms[B].names.push(A_NAME);
    let i9 = w.put(B, A_NAME, HOST_A, 30);
    w.sync(B);
    w.sync(A);
    assert!(new_ids(w.h(A), ALICE).contains(&i9));
    assert!(acked(&w.r, HOST_A).contains(&i9));
    // Two machines with host A: the second exits 1 with the collision line and imports nothing.
    config(w.h(B), HOST_A, "", "");
    w.ms[B].host = HOST_A.to_string();
    let o = sync_bin(w.h(B), &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{COLLISION}\n")));
    logged(w.h(B), "mail sync: stopped: collision");
    let o = sync_bin(w.h(B), &["--take-host"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    assert_eq!(out_of(&o), "zygo: mail sync: 0 sent, 0 delivered\n"); // not counted
    let o = sync_bin(w.h(B), &[]); // the pass after the take-host: still not delivered
    assert_eq!((o.status.code(), out_of(&o)), (Some(0), "zygo: mail sync: 0 sent, 0 delivered\n".into()), "{}", err_of(&o));
    assert!(tip_paths(&w.r).contains(&format!("{A_NAME}@{HOST_A}/{i9}.json"))); // the candidate is still there
    assert_eq!(new_ids(w.h(B), B_ALICE), Vec::<String>::new());
    assert!(!std::fs::read_to_string(sp(w.h(B)).imported).unwrap_or_default().lines().any(|l| l == i9));
    let o = sync_bin(w.h(A), &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{COLLISION}\n")));
    w.mid.extend(state_findings(&sp(w.h(A)).state, &[HOST_A]));
    config(w.h(A), HOST_A2, "", "");
    w.ms[A].host = HOST_A2.to_string();
    let o = sync_bin(w.h(A), &["--new-identity"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    assert!(tip_paths(&w.r).contains(&format!("registry/{HOST_A2}.json")));
    w.finish();
}

#[test] // S§19 #24 (walk 1, part 4): after #11 (twin; `zygo doctor`)
fn no_mail_content_after_the_sync_scenarios_twin() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME), ("C", HOST_A, ALICE, A_NAME)]);
    for i in [A, B] {
        w.sync(i);
    }
    // #11 (twin): C runs a copy of A's state folder and writes the ack; A's next pass stops with the twin line;
    // `--new-identity` with a new host then syncs.
    let it = w.put(B, A_NAME, HOST_A, 31);
    w.sync(B);
    for d in [sp(w.h(C)).mail, sp(w.h(C)).sync] {
        zygo_workspace::mail::ensure_mail_root(&d).unwrap();
    }
    std::fs::copy(sp(w.h(A)).identity, sp(w.h(C)).identity).unwrap();
    std::fs::copy(sp(w.h(A)).state, sp(w.h(C)).state).unwrap();
    w.sync(C);
    assert!(maildir(w.h(C), ALICE, "new").join(format!("{it}.json")).is_file());
    let o = sync_bin(w.h(A), &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{TWIN}\n")));
    logged(w.h(A), "mail sync: stopped: twin");
    assert_eq!(state_of(w.h(A))["last_error"], "twin");
    let doctor_twin = |h: &Harness| {
        let o = zygo(h, &["doctor"], None);
        assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
        out_of(&o).lines().any(|l| l == TWIN)
    };
    assert!(doctor_twin(w.h(A)));
    w.mid.extend(state_findings(&sp(w.h(A)).state, &[HOST_A]));
    config(w.h(A), HOST_A3, "", "");
    w.ms[A].host = HOST_A3.to_string();
    let o = sync_bin(w.h(A), &["--new-identity"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    assert!(tip_paths(&w.r).contains(&format!("registry/{HOST_A3}.json")));
    assert!(!doctor_twin(w.h(A)));
    w.finish();
}

#[test] // S§19 #24 (walk 1, part 5): after #15 (inbox full)
fn no_mail_content_after_the_sync_scenarios_inbox() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    let read_all = |h: &Harness| {
        let o = zygo_in(h, h.root(), &["mail", "read", "--name", B_NAME], &[], None);
        assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    };
    // #15: bob has `max_unread` files in `new/`: the message is not delivered and not acknowledged; a prune keeps it;
    // after bob reads, the next pass delivers it.
    config(w.h(B), HOST_B, "max_unread = 1\n", "");
    let (f1, f2) = (w.put(A, B_NAME, HOST_B, 10), w.put(A, B_NAME, HOST_B, 11));
    assert!(w.sync(A).ends_with("zygo: mail sync: 2 sent, 0 delivered\n"));
    assert!(w.sync(B).ends_with("zygo: mail sync: 0 sent, 1 delivered\n"));
    assert_eq!(new_ids(w.h(B), BOB).len(), 1);
    let ack = acked(&w.r, HOST_B);
    assert_eq!(ack.contains(&f1) as u8 + ack.contains(&f2) as u8, 1, "{ack:?}"); // the one not delivered is not acknowledged
    let (done, waiting) = if ack.contains(&f1) { (&f1, &f2) } else { (&f2, &f1) };
    let o = sync_bin(w.h(B), &["--prune"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    let paths = tip_paths(&w.r);
    assert_eq!(git(&w.r.bare, &["rev-list", "--count", "refs/heads/zygo/mail"]), "1", "the prune made a new root");
    assert!(!paths.contains(&format!("{B_NAME}@{HOST_B}/{done}.json")), "{paths:?}");
    assert!(paths.contains(&format!("{B_NAME}@{HOST_B}/{waiting}.json")), "{paths:?}");
    read_all(w.h(B));
    w.sync(B);
    assert_eq!(new_ids(w.h(B), BOB), vec![waiting.clone()]); // the second one now
    config(w.h(B), HOST_B, "", "");
    w.finish();
}

#[test] // S§19 #24 (walk 1, part 6): after #19 (host rename while mail waits)
fn no_mail_content_after_the_sync_scenarios_rename() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [A, B] {
        w.sync(i);
    }
    // #19: `bob@b` has 3 waiting messages; B changes host to `b2`. B's next pass delivers the 3, deletes
    // `registry/b.json`, and deletes `ack/b.json` after a prune removes the 3. A send to `bob@b` after the first pass
    // is refused; a send to `bob@b2` arrives.
    for n in 12..15 {
        w.put(A, B_NAME, HOST_B, n);
    }
    assert!(w.sync(A).ends_with("zygo: mail sync: 3 sent, 0 delivered\n"));
    config(w.h(B), HOST_B2, "", "");
    w.ms[B].host = HOST_B2.to_string();
    assert!(w.sync(B).ends_with("zygo: mail sync: 0 sent, 3 delivered\n"));
    assert_eq!(new_ids(w.h(B), BOB).len(), 3);
    let paths = tip_paths(&w.r);
    assert!(!paths.contains(&format!("registry/{HOST_B}.json")) && paths.contains(&format!("registry/{HOST_B2}.json")), "{paths:?}");
    assert!(paths.contains(&format!("ack/{HOST_B}.json")), "{paths:?}");
    w.sync(A);
    let o = cli_send(w.h(A), ALICE, &format!("{B_NAME}@{HOST_B}"), &format!("{SUBJ}-15"), &format!("{BODY}-15"));
    assert_eq!((o.status.code(), out_of(&o), files_in(&sp(w.h(A)).outbox).len()), (Some(1), String::new(), 0), "{}", err_of(&o));
    let o = sync_bin(w.h(B), &["--prune"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    w.sync(B);
    assert!(!tip_paths(&w.r).contains(&format!("ack/{HOST_B}.json")), "{:?} {}", tip_paths(&w.r), errors(w.h(B)));
    let i19 = w.put(A, B_NAME, HOST_B2, 16);
    w.sync(A);
    w.sync(B);
    assert!(maildir(w.h(B), BOB, "new").join(format!("{i19}.json")).is_file());
    w.finish();
}

#[test] // S§19 #24 (walk 1, part 7): after #12 (hostile tip)
fn no_mail_content_after_the_sync_scenarios_hostile() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    // A hostile tip in the folder of B's host: none is delivered; no file is written outside bob's maildir and
    // `mail/sync/` but the `errors.log` lines and the git files of the pass's fetch, commit and push.
    w.put(A, B_NAME, HOST_B, 16);
    w.sync(A);
    w.sync(B);
    let (hs, hc) = hostile(&w.r.bare, HOST_B);
    w.made.insert(hc);
    let (many, other, rc) = bad_registries(&w.r.bare);
    w.made.insert(rc);
    let new12 = new_ids(w.h(B), BOB);
    let b = w.h(B);
    let (log12, home12) = (errors(b), tree_state(b.root()));
    w.sync(B);
    let b = w.h(B);
    assert_eq!(new_ids(b, BOB), new12, "#12: a hostile entry was delivered");
    let (s12, gd) = (sp(b), b.repo().join(".git"));
    let admin = PathBuf::from(std::fs::read_to_string(s12.worktree.join(".git")).unwrap().strip_prefix("gitdir: ").unwrap().trim_end());
    let by_design = [
        b.store(WS_ID).dir().join("errors.log"),
        gd.join("refs/remotes/origin/zygo/mail"),
        gd.join("logs/refs/remotes/origin/zygo/mail"),
        admin.join("HEAD"),
        admin.join("index"),
        admin.join("logs/HEAD"),
    ];
    let outside: Vec<PathBuf> = changed(&home12, &tree_state(b.root()))
        .into_iter()
        .filter(|p| !(p.starts_with(mail_dir(&b.paths, WS_ID).join(BOB)) || p.starts_with(&s12.sync) || by_design.contains(p)))
        .collect();
    assert_eq!(outside, Vec::<PathBuf>::new(), "#12: the pass wrote outside bob's maildir, mail/sync/ and its git files");
    let log = errors(b);
    let added: Vec<&str> = log.strip_prefix(log12.as_str()).unwrap_or_else(|| panic!("#12: errors.log was not appended to: {log}")).lines().collect();
    assert_eq!(added.len(), 8, "#12: one errors.log line for each hostile entry and each refused registry: {added:?}");
    for (id, check) in hs.iter().zip(["mode", "mode", "size", "id", "to", "json"]) {
        logged(b, &format!("mail sync: import {id}: {check}"));
    }
    for (blob, check) in [(&many, "members"), (&other, "host")] {
        logged(b, &format!("mail sync: registry file refused: check {check}, object {blob}"));
    }
    let cache = std::fs::read(&s12.members).unwrap();
    assert_eq!(text_findings("B members.json", &cache, &[HOST_R1, HOST_R2, HOST_R3]), Vec::<String>::new());
    let ack = acked(&w.r, HOST_B);
    for id in &hs {
        assert!(ack.contains(id), "{id}: {ack:?}");
    }
    w.finish();
}

/// `zygo <args>` in the checkout of `h` (its current folder is in the workspace, as `zygo config check` needs).
fn zygo_repo(h: &Harness, args: &[&str]) -> Output {
    zygo_in(h, &h.repo(), args, &[], None)
}

#[test] // S§19 #24 (walk 2, part 1): after #8 (two bootstraps at once) and #10 (a moved repository)
fn no_mail_content_after_the_branch_scenarios() {
    // #8 (bootstrap race): no branch on the remote; A and B make their first pass at the same time, so one of them
    // pushes after the other's bootstrap (the real clock decides where; either order is one branch).
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME), ("E", HOST_A, ALICE, A_NAME)]);
    let (to_a, to_b) = (format!("{A_NAME}@{HOST_A}"), format!("{B_NAME}@{HOST_B}"));
    let ida = w.put(A, B_NAME, HOST_B, 1);
    let idb = w.put(B, A_NAME, HOST_A, 2);
    let start = |i: usize| w.h(i).zygo(&["mail", "sync"], &[("ZYGO_WORKSPACE", OsStr::new(WS_ID))]).spawn().unwrap();
    let (ca, cb) = (start(A), start(B));
    let (oa, ob) = (ca.wait_with_output().unwrap(), cb.wait_with_output().unwrap());
    for (l, o) in [("A", &oa), ("B", &ob)] {
        assert_eq!(o.status.code(), Some(0), "{l}: {}", err_of(o));
    }
    w.ms[A].synced = true;
    w.ms[B].synced = true;
    let t = tip(&w.r);
    assert_eq!(git(&w.r.bare, &["rev-list", "--max-parents=0", &t]).lines().count(), 1, "one root");
    let paths = tip_paths(&w.r);
    assert!(paths.contains(&format!("{to_b}/{ida}.json")) && paths.contains(&format!("{to_a}/{idb}.json")), "{paths:?}");
    assert_eq!(tip_blob(&w.r, "ZYGO-MAIL").unwrap(), b"1\n");
    assert_eq!(git(&w.r.bare, &["for-each-ref", "--format=%(refname)", "refs/heads/zygo/"]), "refs/heads/zygo/mail");
    // Each message is in its target's `new/` once, after the next passes.
    for i in [A, B, A, B] {
        w.sync(i);
    }
    assert_eq!((new_ids(w.h(A), ALICE), new_ids(w.h(B), BOB)), (vec![idb.clone()], vec![ida.clone()]));
    // #10 (moved repository): a new home E with A's host, whose other workspace state holds A's identity.
    let other = SyncPaths::new(&w.h(E).paths, OTHER_WS).unwrap();
    std::fs::create_dir_all(other.mail.parent().unwrap()).unwrap();
    for d in [&other.mail, &other.sync] {
        zygo_workspace::mail::ensure_mail_root(d).unwrap();
    }
    std::fs::copy(sp(w.h(A)).identity, &other.identity).unwrap();
    let refs0 = git(&w.r.bare, &["for-each-ref"]);
    let o = sync_bin(w.h(E), &[]);
    let moved = format!("{COLLISION} The workspace state {OTHER_WS} on this machine also holds that identity.\n");
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), moved));
    logged(w.h(E), "mail sync: stopped: collision");
    assert_eq!(git(&w.r.bare, &["for-each-ref"]), refs0);
    w.finish();
}

#[test] // S§19 #24 (walk 2, part 2): after #7 (own branch only)
fn no_mail_content_after_the_branch_scenarios_own_branch() {
    // #7 (own branch only): `zygo/mail` without `ZYGO-MAIL`, then `sync = "main"`, then no host.
    let mut w = walk_helper(&[("D", HOST_B2, BOB, B_NAME)]);
    let readme = git_in(&w.r.bare, &["hash-object", "-w", "--stdin"], b"x\n");
    let tree = git_in(&w.r.bare, &["mktree"], format!("100644 blob {readme}\tREADME\n").as_bytes());
    let root = git(&w.r.bare, &["commit-tree", &tree, "-m", "test root"]);
    git(&w.r.bare, &["update-ref", "refs/heads/zygo/mail", &root]);
    w.made.insert(root.clone());
    let refs3 = git(&w.r.bare, &["for-each-ref"]);
    assert!(refs3.lines().any(|l| l.ends_with("\trefs/heads/main")) && refs3.lines().any(|l| l.ends_with("\trefs/heads/zygo/mail")), "{refs3}");
    let d = w.h(D);
    let o = sync_bin(d, &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{MARKER_LINE}\n")));
    assert_eq!(tip(&w.r), root);
    assert_eq!(git(&w.r.bare, &["for-each-ref"]), refs3);
    logged(d, "mail sync: stopped: marker");
    assert_eq!(state_of(d)["last_error"], "marker");
    d.config(&format!("[mail]\nhost = \"{HOST_B2}\"\n[mail.workspace.app]\nsync = \"main\"\n"));
    let o = sync_bin(d, &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{BAD_BRANCH}\n")));
    assert_eq!(git(&w.r.bare, &["for-each-ref"]), refs3);
    let o = zygo_repo(d, &["config", "check"]);
    let line = "error: mail.workspace.app.sync: must match ^zygo/[a-z0-9][a-z0-9-]{0,31}$";
    assert_eq!(o.status.code(), Some(11), "{} {}", out_of(&o), err_of(&o));
    assert!(out_of(&o).lines().any(|l| l == line), "{}", out_of(&o));
    d.config("[mail]\n[mail.workspace.app]\nsync = \"zygo/mail\"\n");
    let o = sync_bin(d, &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{NO_HOST}\n")));
    assert_eq!(git(&w.r.bare, &["for-each-ref"]), refs3);
    let o = zygo_repo(d, &["config", "check"]);
    let line = "error: mail.host: set [mail] host to turn on mail sync; zygo does not publish the system host name";
    assert_eq!(o.status.code(), Some(11), "{} {}", out_of(&o), err_of(&o));
    assert!(out_of(&o).lines().any(|l| l == line), "{}", out_of(&o));
    assert_eq!(tip(&w.r), root);
    w.finish();
}

/// Plants one forbidden value at a time in each output that S§19 #24 names, on machine `i` of `w`, and asserts that
/// the scan of the walk reports each at once: the scan is clean first, and each plant adds a finding that names its
/// value and its place. `w` must have run a pass (the scan reads each store of a synced machine).
fn planted_values_are_found(w: &Walk, i: usize) {
    let (h, clean) = (w.h(i), w.findings());
    assert_eq!(clean, Vec::<String>::new(), "the walk is not clean before the plant");
    let mut seen = clean.len();
    let mut step = |what: &str, place: &str, marker: &str| {
        let f = w.findings();
        assert!(f.len() > seen, "{what}: the plant added no finding: {f:?}");
        assert!(f.iter().any(|l| l.contains(place) && l.ends_with(&format!("holds {marker}"))), "{what}: no finding for {place} and {marker}: {f:?}");
        seen = f.len();
    };
    // errors.log: one line with a member name.
    let log = h.store(WS_ID).dir().join("errors.log");
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
    std::io::Write::write_all(&mut f, format!("2026-12-10T00:00:00Z mail sync: outbox x: refused: {A_NAME}\n").as_bytes()).unwrap();
    drop(f);
    step("errors.log", "errors.log", A_NAME);
    // session.log: a line with a host name.
    let sess = h.root().join("sess-planted");
    std::fs::create_dir_all(&sess).unwrap();
    std::fs::write(sess.join("session.log"), format!("{HOST_A}\n")).unwrap();
    step("session.log", "session.log", HOST_A);
    // The usage store: a text value in a table.
    let db = rusqlite::Connection::open(&h.paths.usage_db).unwrap();
    db.execute_batch(&format!("CREATE TABLE planted (v TEXT); INSERT INTO planted VALUES ('{SUBJ}');")).unwrap();
    drop(db);
    step("usage store", "table planted", SUBJ);
    // A commit message in the bare repository (an unreachable commit counts).
    let tree = git(&w.r.bare, &["rev-parse", "refs/heads/main^{tree}"]);
    git(&w.r.bare, &["commit-tree", &tree, "-m", &format!("{BODY}")]);
    step("commit message", "commit", BODY);
    // A ref name in the bare repository.
    git(&w.r.bare, &["update-ref", &format!("refs/heads/zygo/{HOST_B}"), "refs/heads/main"]);
    step("ref name", "ref refs/heads/zygo/", HOST_B);
}

#[test] // S§19 #24 (walk 1): a value planted in each output of the sync walks is found by their scan
fn planted_values_fail_the_sync_walk() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    w.put(A, B_NAME, HOST_B, 1);
    w.sync(A);
    w.sync(B);
    planted_values_are_found(&w, A);
}

#[test] // S§19 #24 (walk 2): a value planted in each output of the branch walk is found by its scan
fn planted_values_fail_the_branch_walk() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("E", HOST_A, ALICE, A_NAME)]);
    w.sync(A);
    let e = 1; // the second machine
    let o = sync_bin(w.h(e), &[]);
    assert_eq!((o.status.code(), err_of(&o)), (Some(1), format!("{COLLISION}\n")));
    planted_values_are_found(&w, e);
}

/// Whether the sync lock of `h` is held now: a taker is refused (`WouldBlock`). The test's own handle is closed
/// before this returns.
fn sync_lock_held(h: &Harness) -> bool {
    let Ok(lock) = std::fs::OpenOptions::new().read(true).write(true).open(sp(h).lock) else { return false };
    matches!(fs4::FileExt::try_lock(&lock), Err(fs4::TryLockError::WouldBlock))
}

/// Waits (at most 8 s, a test bound) until `done` holds and the sync child of `h` has released its lock, so that no
/// child of the walk runs when the scan starts.
fn child_done(h: &Harness, what: &str, done: impl Fn() -> bool) {
    let t0 = Instant::now();
    while !(done() && !sync_lock_held(h)) {
        assert!(t0.elapsed() < Duration::from_secs(8), "{what}: the sync child did not finish within 8 s");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test] // S§19 #24 (walk 1, part 8): after #1 (a CLI send) and #22 (a send and a watch start the real sync child)
fn no_mail_content_after_the_sync_scenarios_child() {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    // A send starts the child with no gap: the message is on the tip without a `zygo mail sync` of the test.
    let o = cli_send(w.h(A), ALICE, &format!("{B_NAME}@{HOST_B}"), &format!("{SUBJ}-1"), &format!("{BODY}-1"));
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    let id = out_of(&o).strip_prefix("sent ").and_then(|r| r.split(' ').next()).unwrap().to_string();
    child_done(w.h(A), "send", || files_in(&sp(w.h(A)).outbox).is_empty() && tip_paths(&w.r).contains(&format!("{B_NAME}@{HOST_B}/{id}.json")));
    // A watch on B starts the child, which imports the message; the next look shows it.
    let o = zygo_in(w.h(B), w.h(B).root(), &["mail", "watch", B_NAME, "--timeout", "0s"], &[], None);
    assert_eq!((o.status.code(), out_of(&o)), (Some(1), String::new()), "{}", err_of(&o)); // no mail yet: the timeout
    child_done(w.h(B), "watch", || new_ids(w.h(B), BOB) == vec![id.clone()]);
    let o = zygo_in(w.h(B), w.h(B).root(), &["mail", "read", "--name", B_NAME], &[], None);
    assert!(out_of(&o).starts_with(&format!("{id} {A_NAME}@{HOST_A} ")), "{} {}", out_of(&o), err_of(&o));
    w.finish();
}

/// The `(sent, delivered)` counts of a sync summary line (`zygo: mail sync: <n> sent, <m> delivered`).
fn counts(summary: &str) -> (usize, usize) {
    let last = summary.lines().last().unwrap_or_default();
    let (sent, delivered) = last
        .strip_prefix("zygo: mail sync: ")
        .and_then(|r| r.strip_suffix(" delivered"))
        .and_then(|r| r.split_once(" sent, "))
        .unwrap_or_else(|| panic!("no summary line: {summary:?}"));
    (sent.parse().unwrap(), delivered.parse().unwrap())
}

/// S§19 #13: `n` messages for `bob@<host>` (ULIDs `01KQ7X<20 digits>`) added on top of the tip in one test commit, the
/// way another machine's pushes would. The folder `bob@<host>/` must be at the tip. Returns the ids and the commit.
fn bulk_for_bob(bare: &Path, host: &str, n: usize) -> (Vec<String>, String) {
    let dir = tempfile::tempdir().unwrap();
    let ids: Vec<String> = (0..n).map(|i| format!("01KQ7X{i:020}")).collect();
    let mut paths = String::new();
    for id in &ids {
        let m = json!({"version": 1, "id": id, "from": format!("{A_NAME}@{HOST_A}"), "to": format!("{B_NAME}@{host}"),
            "sent_at": "2026-11-25T10:00:00Z", "subject": format!("{SUBJ}-bulk"), "body": format!("{BODY}-bulk")});
        let p = dir.path().join(format!("{id}.json"));
        std::fs::write(&p, serde_json::to_vec(&m).unwrap()).unwrap();
        paths.push_str(&format!("{}\n", p.display()));
    }
    let blobs = git_in(bare, &["hash-object", "-w", "--stdin-paths"], paths.as_bytes());
    let lines: Vec<String> = blobs.lines().zip(&ids).map(|(b, id)| format!("100644 blob {b}\t{id}.json")).collect();
    (ids.clone(), add_entries(bare, &format!("{B_NAME}@{host}"), &lines))
}

/// The walk of S§19 #13: the import cap through the binary. 520 messages wait for `bob@b`, and 490 of them are in B's
/// imported log already (delivered before, their files gone from `new/`), as in `sync_pass.rs`
/// `one_pass_reads_at_most_500_candidates_across_moved_attempts`; the real cap is 500 candidates for each pass, so the
/// first sync delivers 10 and acknowledges 500, and the second delivers the other 20. (1200 deliveries at 500 for each
/// pass take about 80 s with the debug binary, over the 10 s of a test.) The caller scans.
fn import_cap_walk() -> Walk {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    config(w.h(B), HOST_B, "max_unread = 5000\n", ""); // the default 500 would stop the import at 500 unread
    for i in [B, A, B] {
        w.sync(i);
    }
    let first = w.put(A, B_NAME, HOST_B, 1);
    assert_eq!(counts(&w.sync(A)), (1, 0));
    assert_eq!(counts(&w.sync(B)), (0, 1));
    let (ids, commit) = bulk_for_bob(&w.r.bare, HOST_B, 520);
    w.made.insert(commit);
    let log: String = ids[..490].iter().map(|id| format!("{id}\n")).collect();
    std::fs::OpenOptions::new().append(true).open(sp(w.h(B)).imported).unwrap().write_all(log.as_bytes()).unwrap();
    assert_eq!(counts(&w.sync(B)), (0, 10), "S§19 #13: one pass reads 500 candidates");
    assert_eq!(acked(&w.r, HOST_B).len(), 501, "the first message and 500 candidates");
    assert_eq!(new_ids(w.h(B), BOB).len(), 11);
    assert_eq!(counts(&w.sync(B)), (0, 20), "S§19 #13: the next pass takes the rest");
    assert_eq!(counts(&w.sync(B)), (0, 0));
    let mut have = new_ids(w.h(B), BOB);
    have.retain(|id| *id != first);
    let mut want = ids[490..].to_vec();
    want.sort();
    assert_eq!(have, want, "each message once");
    assert_eq!(acked(&w.r, HOST_B).len(), 521);
    w
}

#[test] // S§19 #24 (walk 3, part 1): after #13 (the import cap)
fn no_mail_content_after_import_and_prune_cap() {
    import_cap_walk().finish();
}

/// The walk of S§19 #14, #17 and #18: a prune drops what the acks list and keeps what they do not, in the pass that
/// pushes; a message that comes back after a prune is not delivered a second time. The caller scans.
fn prune_walk() -> Walk {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    let m1 = w.put(A, B_NAME, HOST_B, 1);
    let m1_file = sp(w.h(A)).outbox.join(format!("{m1}.json"));
    let m1_bytes = std::fs::read(&m1_file).unwrap();
    assert_eq!(counts(&w.sync(A)), (1, 0));
    assert_eq!(counts(&w.sync(B)), (0, 1), "B delivers m1 and acknowledges it");
    // #17 and #18: A writes m2, and its pass pushes m2 and prunes in the same pass (`--prune` makes it due). The new
    // root holds m2, which no ack lists, and not m1, which the ack of b lists.
    let m2 = w.put(A, B_NAME, HOST_B, 2);
    let o = sync_bin(w.h(A), &["--prune"]);
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    w.ms[A].synced = true;
    let t = tip(&w.r);
    assert_eq!(git(&w.r.bare, &["rev-list", "--count", &t]), "1", "the prune made one root");
    let paths = tip_paths(&w.r);
    let (p1, p2) = (format!("{B_NAME}@{HOST_B}/{m1}.json"), format!("{B_NAME}@{HOST_B}/{m2}.json"));
    assert!(!paths.contains(&p1) && paths.contains(&p2), "{paths:?}");
    // B, idle the whole time, delivers m2 once and m1 not again.
    assert_eq!(counts(&w.sync(B)), (0, 1));
    assert_eq!(new_ids(w.h(B), BOB), vec![m1.clone(), m2.clone()]);
    // #14: the push of m1 happens again after the prune (the crash between the push and the outbox delete): the file is
    // on the tip again and B delivers it zero more times.
    std::fs::write(&m1_file, m1_bytes).unwrap();
    assert_eq!(counts(&w.sync(A)), (1, 0));
    assert!(tip_paths(&w.r).contains(&p1), "m1 is on the tip again");
    assert_eq!(counts(&w.sync(B)), (0, 0), "no second delivery");
    assert_eq!(new_ids(w.h(B), BOB), vec![m1, m2]);
    w
}

#[test] // S§19 #24 (walk 3, part 2): after #14 (no second delivery), #17 (a prune in the pass that pushes) and #18 (a prune keeps the unacknowledged)
fn no_mail_content_after_import_and_prune() {
    prune_walk().finish();
}

/// The text that the wake types into an idle pane (M§7.3 step 2; `plugins/zygo-mail/src/wake.rs` `WAKE_TEXT`).
const WAKE_TEXT: &str = "zygo: you have mail; read it with mail_read";
/// The launcher session of bob on machine B in the wake walk: ASCII letters and digits only.
const LAUNCHER: &str = "01JWAKEWALK00000000000AAAA";
/// The link to the session folder of bob's launcher under the home, where `session_logs` reads `sess-*`.
const HOOK_DIR: &str = "sess-w";

/// A loopback server that answers every request with `200` and the status of `session` with no request state (AU26
/// rule 3 is skipped); the port.
fn status_server(session: &str) -> u16 {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    let body = json!({"session": session, "profile": null, "work": null, "used_context": null, "effective_window": null,
        "compact": null, "cache_read_share": null, "expires_at": ""})
    .to_string();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            let _ =
                write!(s, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        }
    });
    port
}

/// Bob of machine `h` as a pane member of a live launcher session `LAUNCHER`, as the wake of M§7.3 finds it: the
/// session folder (`token`, a lock held on `pid` while the returned file lives, an idle `activity.json`, a proxy status
/// with no request state) and a `tmux` stub that records each call in the returned path and answers the pane checks.
fn live_bob(h: &Harness) -> (std::fs::File, PathBuf) {
    h.seed(WS_ID, &mut |w| {
        let m = w.members.get_mut(BOB).unwrap();
        m.zygo_session = Some(LAUNCHER.into());
        m.state = zygo_workspace::state::MemberState::Running;
    });
    let d = hook_session(h);
    std::fs::write(d.join("token"), "t").unwrap();
    std::fs::write(d.join("activity.json"), r#"{"version":1,"busy":false}"#).unwrap();
    std::fs::write(d.join("url"), format!("http://127.0.0.1:{}/", status_server(LAUNCHER))).unwrap();
    let pid = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.join("pid")).unwrap();
    fs4::FileExt::try_lock(&pid).unwrap();
    let calls = h.root().join("tmux-calls");
    let t = h.bin.join("tmux");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{log}'\ncase \"$*\" in\n*@zygo-ws*) echo {WS_ID};;\n*list-panes*) echo '%1|{BOB}';;\n*@zygo-pane*) echo {BOB};;\nesac\nexit 0\n",
        log = calls.display()
    );
    std::fs::write(&t, script).unwrap();
    std::fs::set_permissions(&t, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    common::workspace::ready_exe(&t);
    let _ = std::fs::remove_file(&calls); // the `--version` call of `ready_exe`
    (pid, calls)
}

/// The tmux calls of `calls` that type: the `send-keys` lines, each without its `-S <socket> -u` head.
fn typed(calls: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(calls).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once(" send-keys ").map(|(_, r)| r.to_string())).collect()
}

/// The session folder of bob's launcher on `h`, as a launch writes it: the view with the workspace member and mail on,
/// and the default set. `<root>/HOOK_DIR` links to it.
fn hook_session(h: &Harness) -> PathBuf {
    let sd = SessionDir::new(h.paths.sessions_dir.join(LAUNCHER));
    sd.create().unwrap();
    let ws = zygo_core::session_view::ViewWorkspace {
        member: zygo_core::session_view::Member { ws_id: WS_ID.into(), pane: BOB.into(), ..Default::default() },
        ..Default::default()
    };
    SessionView {
        session: "w".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        workspace: Some(ws),
        mail: true,
        ..Default::default()
    }
    .save(&sd)
    .unwrap();
    zygo_plugins::testing::default_set_active(&h.paths, &[]).unwrap().save(&sd).unwrap();
    std::os::unix::fs::symlink(&sd.root, h.root().join(HOOK_DIR)).unwrap();
    sd.root
}

/// `zygo hook workspace --agent claude-code --event <event>` in the hook session `dir` of `h`, with `input` on stdin.
fn hook_event(h: &Harness, dir: &Path, event: &str, input: &Value) -> Output {
    let a = ["hook", "workspace", "--agent", "claude-code", "--event", event];
    zygo_in(h, h.root(), &a, &[("ZYGO_SESSION_DIR", dir.as_os_str())], Some(input.to_string().as_bytes()))
}

/// The start time of the last sync child of `h` (`mail/sync/last_start`); `None` when it was never written.
fn last_start(h: &Harness) -> Option<Vec<u8>> {
    std::fs::read(sp(h).last_start).ok()
}

/// The walk of S§19 #23: after B's import an idle bob gets the wake text through tmux, once within `wake_gap`, and
/// no mail text; a busy bob gets none and its `Stop` hook blocks with the M§7.1 line. Returns the walk and the two
/// handles that keep bob's launcher live. The caller scans.
fn wake_walk() -> (Walk, std::fs::File) {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    let (pid, calls) = live_bob(w.h(B));
    // An idle bob: the import of the first message types the wake text and the Enter, once.
    w.put(A, B_NAME, HOST_B, 1);
    w.sync(A);
    assert_eq!(counts(&w.sync(B)), (0, 1));
    assert_eq!(typed(&calls), vec![format!("-t %1 -l -- {WAKE_TEXT}"), "-t %1 Enter".to_string()], "{:?}", std::fs::read_to_string(&calls));
    // A busy bob: the second import types nothing, even with the gap file gone.
    std::fs::write(h_activity(w.h(B)), r#"{"version":1,"busy":true}"#).unwrap();
    std::fs::remove_file(maildir(w.h(B), BOB, "new").parent().unwrap().join("wake.json")).unwrap();
    w.put(A, B_NAME, HOST_B, 2);
    w.sync(A);
    assert_eq!(counts(&w.sync(B)), (0, 1));
    assert_eq!(typed(&calls).len(), 2, "a busy member is not woken: {:?}", std::fs::read_to_string(&calls));
    // Its `Stop` hook blocks with the delivery line.
    let dir = w.h(B).paths.sessions_dir.join(LAUNCHER);
    // The start gap of S§8.4 is open now, so the hook starts no child that could run while the scan reads.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::write(sp(w.h(B)).last_start, now.to_string()).unwrap();
    let before = last_start(w.h(B));
    let o = hook_event(w.h(B), &dir, "stop", &json!({"hook_event_name": "Stop", "stop_hook_active": false}));
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    let block: Value = serde_json::from_str(&out_of(&o)).unwrap_or_else(|e| panic!("{e}: {:?} {}", out_of(&o), err_of(&o)));
    assert_eq!(block, json!({"decision": "block", "reason": "zygo: 2 new messages; read them with mail_read"}));
    assert_eq!(last_start(w.h(B)), before, "the hook started a sync child");
    (w, pid)
}

/// `activity.json` of the launcher session of bob on `h`.
fn h_activity(h: &Harness) -> PathBuf {
    h.paths.sessions_dir.join(LAUNCHER).join("activity.json")
}

#[test] // S§19 #24 (walk 3, part 3): after #23 (the wake of an idle bob, none for a busy one, the Stop hook)
fn no_mail_content_after_hooks_wake_and_text_wake() {
    let (w, _live) = wake_walk();
    w.finish();
}

/// `zygo mcp --agent claude-code` in the session `dir` of `h`, one `tools/call` of `tool` with `{}`: the JSON text of
/// the tool's reply.
fn mcp_call(h: &Harness, dir: &Path, tool: &str) -> Value {
    let input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": {}}}),
    ]
    .map(|v| format!("{v}\n"))
    .concat();
    let o = zygo_in(h, h.root(), &["mcp", "--agent", "claude-code"], &[("ZYGO_SESSION_DIR", dir.as_os_str())], Some(input.as_bytes()));
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    let reply = out_of(&o)
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["id"] == 2)
        .unwrap_or_else(|| panic!("no reply to {tool}: {} {}", out_of(&o), err_of(&o)));
    let text = reply["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
    serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

/// Opens the start gap of S§8.4 on `h` (`mail/sync/last_start` is now), so that a hook or a watch starts no sync child
/// that could run while the scan reads.
fn open_gap(h: &Harness) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::write(sp(h).last_start, now.to_string()).unwrap();
}

/// The walk of S§19 #27 and #28: after a sync on B that sees a's registry, the session text of bob lists the address
/// of alice, and `mail_list` returns it; a subject with the escape sequence `\x1b[2J` is printed as text by `zygo mail
/// watch` and `zygo mail read`. The caller scans.
fn text_walk() -> Walk {
    let mut w = walk_helper(&[("A", HOST_A, ALICE, A_NAME), ("B", HOST_B, BOB, B_NAME)]);
    for i in [B, A, B] {
        w.sync(i);
    }
    w.h(B).seed(WS_ID, &mut |ws| {
        let bob = ws.members.get_mut(BOB).unwrap();
        assert!(bob.pending.is_none());
        bob.zygo_session = Some(LAUNCHER.into());
        bob.state = zygo_workspace::state::MemberState::Running;
    });
    let dir = hook_session(w.h(B));
    let subject = format!("\u{1b}[2J{SUBJ}-esc");
    let id = put_msg(w.h(A), (A_NAME, HOST_A), (B_NAME, HOST_B), &subject, &format!("{BODY}-esc"));
    w.sync(A);
    assert_eq!(counts(&w.sync(B)), (0, 1));
    open_gap(w.h(B));
    let alice = format!("{A_NAME}@{HOST_A}");
    // #27: the session text.
    let start = json!({"hook_event_name": "SessionStart", "source": "startup"}).to_string();
    let o = zygo_in(w.h(B), w.h(B).root(), &["hook", "session-start"], &[("ZYGO_SESSION_DIR", dir.as_os_str())], Some(start.as_bytes()));
    assert_eq!(o.status.code(), Some(0), "{}", err_of(&o));
    let v: Value = serde_json::from_str(&out_of(&o)).unwrap_or_else(|e| panic!("{e}: {:?} {}", out_of(&o), err_of(&o)));
    let text = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
    assert!(text.contains(&format!("Other machines: {alice};")), "{text}");
    // #27: `mail_list` returns it.
    let list = mcp_call(w.h(B), &dir, "mail_list");
    assert_eq!(list["remote"], json!([alice]), "{list}");
    assert_eq!(list["unread"], 1);
    // #28: the escape sequence is text in `watch` and in `read`.
    let shown = format!("{id} {alice} \\u{{1b}}[2J{SUBJ}-esc");
    let o = zygo_in(w.h(B), w.h(B).root(), &["mail", "watch", B_NAME, "--timeout", "0s"], &[], None);
    assert_eq!((o.status.code(), out_of(&o)), (Some(0), format!("{shown}\n")), "{}", err_of(&o));
    assert!(!o.stdout.contains(&0x1b));
    let o = zygo_in(w.h(B), w.h(B).root(), &["mail", "read", "--name", B_NAME], &[], None);
    assert!(
        out_of(&o).contains(&format!("{id} {alice} ")) && out_of(&o).contains(&format!("\\u{{1b}}[2J{SUBJ}-esc")),
        "{} {}",
        out_of(&o),
        err_of(&o)
    );
    assert!(!o.stdout.contains(&0x1b));
    w
}

#[test] // S§19 #24 (walk 3, part 4): after #27 (the session text and `mail_list`) and #28 (a terminal escape in a subject)
fn no_mail_content_after_hooks_wake_and_text_text() {
    text_walk().finish();
}

#[test] // S§19 #24 (walk 3): a value planted in each output of the import walks is found by their scan
fn planted_values_fail_the_import_cap_walk() {
    planted_values_are_found(&import_cap_walk(), B);
}

#[test] // S§19 #24 (walk 3): a value planted in each output of the prune walk is found by its scan
fn planted_values_fail_the_import_and_prune_walk() {
    planted_values_are_found(&prune_walk(), A);
}

/// A value planted in the session log of the hook session of bob (`HOOK_DIR`) is found by the scan of `w`.
fn planted_in_hook_session_log(w: &Walk) {
    let clean = w.findings().len();
    let log = w.h(B).root().join(HOOK_DIR).join("session.log");
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
    std::io::Write::write_all(&mut f, format!("2026-12-10T00:00:00Z stop: {HOST_A}\n").as_bytes()).unwrap();
    drop(f);
    let found = w.findings();
    assert!(found.len() > clean, "the plant added no finding: {found:?}");
    assert!(found.iter().any(|l| l.contains(HOOK_DIR) && l.ends_with(&format!("holds {HOST_A}"))), "{found:?}");
}

#[test] // S§19 #24 (walk 4): a value planted in each output of the wake walk, and in the hook session log, is found by its scan
fn planted_values_fail_the_wake_walk() {
    let (w, _live) = wake_walk();
    planted_in_hook_session_log(&w);
}

#[test] // S§19 #24 (walk 4): a value planted in each output of the text walk is found by its scan
fn planted_values_fail_the_text_walk() {
    let w = text_walk();
    planted_values_are_found(&w, B);
}
