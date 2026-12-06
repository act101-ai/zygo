//! MS-22: the scanners of the no-mail-content check (mail sync design S-C2, S§6.5, S§19 #24 as rewritten
//! 2026-11-26): each finds a planted marker in a log, a state file, the usage store, a commit or a ref name. PH-22: the
//! scenario walks of this file drove the mail sync in process through the seams of the crate `zygo-mail-sync`; the
//! sync is now in the plugin `zygo-mail`, and the walks were removed with the crate.
#![cfg(unix)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_hooks::mail_sync::SyncPaths;
use zygo_workspace::mail::mail_dir;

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

/// Author's call 7: both tests hold it, so no in-process lock meets a child that another test thread forks.
static SERIAL: Mutex<()> = Mutex::new(());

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

/// The hermetic environment of one test ([`hermetic`]). Its drop gives the process its variables back, then removes
/// the home folder (MS-22 review F5), so no run leaves a folder.
struct Hermetic {
    saved: Vec<(&'static str, Option<OsString>)>,
    _home: TempDir,
}
impl Drop for Hermetic {
    fn drop(&mut self) {
        // SAFETY: the test drops the guard under `SERIAL`, after every process and thread it started has ended.
        unsafe {
            for (k, v) in &self.saved {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
}

/// Author's call 3: the in-process sync starts git through `git_command`, which reads the global config of `HOME`.
/// It builds the stub agent with the real `HOME` (its cargo home, once per process), then sets the process `HOME`
/// and `XDG_CONFIG_HOME` to a new empty folder in the temporary folder and removes the git variables of [`CLEARED`],
/// until the returned guard drops.
fn hermetic() -> Hermetic {
    common::stub_agent();
    let t = tempfile::Builder::new().prefix("home").tempdir().unwrap();
    let h = t.path().canonicalize().unwrap();
    std::fs::create_dir_all(h.join(".config")).unwrap();
    let saved = ["HOME", "XDG_CONFIG_HOME"].iter().chain(CLEARED).map(|k| (*k, std::env::var_os(k))).collect();
    // SAFETY: every test calls `hermetic()` first, under `SERIAL`, before it starts a process or a thread.
    unsafe {
        std::env::set_var("HOME", &h);
        std::env::set_var("XDG_CONFIG_HOME", h.join(".config"));
        for k in CLEARED {
            std::env::remove_var(k);
        }
    }
    Hermetic { saved, _home: t }
}

/// `git` with no global or system config and no template folder, so the hooks, signing, templates and `insteadOf`
/// rules of the user who runs the tests cannot change a result. Every git that the test starts is made here.
fn git_cmd() -> Command {
    let mut c = Command::new("git");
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
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // MS-22 review F5: the hermetic home goes with its guard.
    let home = {
        let _h = hermetic();
        PathBuf::from(std::env::var_os("HOME").unwrap())
    };
    assert!(!home.exists(), "{}: the hermetic home stays after its guard", home.display());
    let _h = hermetic();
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
