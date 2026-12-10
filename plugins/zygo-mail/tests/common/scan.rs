//! The no-content scanner of the plugin walks (mail sync design S-C2, S§6.5, S§19 #24): the plugin-side form of the
//! scanners of `crates/zygo/tests/mail_sync_no_content.rs`. A [`Walk`] holds the bare remote and the machines of one
//! scenario walk and scans every output that a plugin pass writes:
//!
//! - the workspace state folder of each machine (`errors.log`, `mail/sync/state.json` and the rest): each file for
//!   every marker, but the files that S-C2 allows to hold one (a maildir file, the outbox with `refused/`,
//!   `incoming/`, `members.json`, `workspace.json` with its own member names only, `state.json` with its own
//!   hosts only), and the name of each entry;
//! - the workspace cache folder of each machine (the side-branch worktree folder, which holds no checked-out file);
//! - the git folder of each machine's user repository and of the bare remote: each commit and tag object for every
//!   marker, each commit that the test did not make against the message and the author of S§6.5, each ref name, the
//!   reflogs, and the admin folder of each linked worktree (its index for the content markers only).
//!
//! `usage.db` and `session.log` are outputs of the core that a plugin pass never writes; the binary walks scan them.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::{git, git_in, plain, Machine, Remote, WS_ID};

/// S§6.5: the message of every commit that zygo writes.
const MESSAGE: &str = "zygo mail [skip ci]";
/// S§6.5: the author and the committer of every commit that zygo writes.
const ZYGO_ID: &str = "zygo <zygo@zygo.invalid>";

/// The outputs that [`Walk::planted`] plants one value in.
pub const PLANTS: usize = 14;

/// The forbidden values of a walk: `all` are scanned everywhere; `content` (the subject and the body) are the only
/// ones scanned in the index of a linked worktree, which holds paths with host and member names by design (S-C2).
#[derive(Clone, Copy)]
pub struct Markers {
    pub all: &'static [&'static str],
    pub content: &'static [&'static str],
}

/// What a scan read.
#[derive(Debug, Default, PartialEq)]
pub struct Read {
    pub files: usize,
    pub commits: usize,
    pub refs: usize,
}

/// One machine of a walk: its own member names (its `workspace.json` holds them, M§6) and its own hosts (the keys
/// of its `state.json` name them, S§7.5).
struct Scanned<'a> {
    m: &'a Machine,
    own_names: Vec<&'static str>,
    own_hosts: Vec<&'static str>,
}

/// The scan of one scenario walk.
pub struct Walk<'a> {
    remote: &'a Remote,
    machines: Vec<Scanned<'a>>,
    markers: Markers,
    /// The commits that the test made (the seed, `advance`): S§6.5 does not apply to them, the markers do.
    test_made: BTreeSet<String>,
}

impl<'a> Walk<'a> {
    /// A walk on `remote`; `test_made` are the commits that the test made before the scenario ([`seed`]).
    pub fn new(remote: &'a Remote, markers: Markers, test_made: Vec<String>) -> Walk<'a> {
        Walk { remote, machines: Vec::new(), markers, test_made: test_made.into_iter().collect() }
    }

    /// Adds machine `m` with its own member names and its own hosts.
    pub fn machine(mut self, m: &'a Machine, own_names: &[&'static str], own_hosts: &[&'static str]) -> Walk<'a> {
        self.machines.push(Scanned { m, own_names: own_names.to_vec(), own_hosts: own_hosts.to_vec() });
        self
    }

    /// Marks commits that the test made after [`Walk::new`] (the return of `common::advance`).
    pub fn made(&mut self, ids: impl IntoIterator<Item = String>) {
        self.test_made.extend(ids);
    }

    /// Scans every output; returns what it read and the findings.
    pub fn scan(&self) -> (Read, Vec<String>) {
        let (mut read, mut found) = (Read::default(), Vec::new());
        let mut add = |r: Read, f: Vec<String>| {
            read.files += r.files;
            read.commits += r.commits;
            read.refs += r.refs;
            found.extend(f);
        };
        for s in &self.machines {
            let (r, f) = self.state_folder_findings(s);
            add(r, f);
            let cache = s.m.wt.parent().unwrap();
            let (files, f) = files_findings(cache, self.markers.all);
            add(Read { files, ..Read::default() }, f);
            let (r, f) = self.repo_findings(&s.m.root);
            add(r, f);
        }
        let (r, f) = self.repo_findings(&self.remote.bare);
        add(r, f);
        (read, found)
    }

    /// Scans, then asserts no finding and that the scan read files, commits and refs of each machine's repository.
    pub fn finish(self) {
        let (read, found) = self.scan();
        assert!(found.is_empty(), "forbidden values in the outputs of the walk:\n{}", found.join("\n"));
        assert!(read.files >= self.machines.len() * 2, "the scan read {} files", read.files);
        assert!(read.commits > 0 && read.refs > 0, "the scan read {read:?}");
    }

    /// Plants one forbidden value in each of the [`PLANTS`] outputs of the first machine and of the remote, scans, and
    /// asserts that each value is found (a finding that names the planted file, ref or commit). Returns those findings.
    /// The outputs are changed: use a walk of its own.
    pub fn planted(&self) -> Vec<String> {
        let s = &self.machines[0];
        let (m, bare) = (s.m, &self.remote.bare);
        let marker = self.markers.all[0];
        let state = m.paths.workspaces_dir().join(WS_ID);
        let mut needles = Vec::new();
        // 1 errors.log, 2 workspace.json, 3 state.json (a key that is not an own file), 4 a file name.
        append(&state.join("errors.log"), &format!("x {marker}\n"));
        edit_json(&state.join("workspace.json"), |v| v["x"] = marker.into());
        edit_json(&m.sp().state, |v| v["pushed"][format!("registry/{marker}.json")] = "0".repeat(40).into());
        fs::write(state.join(format!("planted-4-{marker}")), b"").unwrap();
        needles.extend(["errors.log".to_string(), "workspace.json".into(), "state.json".into(), "planted-4-".into()]);
        // 5 a file in the cache folder.
        fs::write(m.wt.parent().unwrap().join("planted-5"), marker).unwrap();
        needles.push("planted-5".into());
        // 6 a commit, 7 a ref name, 14 a tag object in the user repository.
        let c = plant_commit(&m.root, marker);
        git(&m.root, &["update-ref", &format!("refs/heads/planted-7-{marker}"), &c]);
        git(&m.root, &["tag", "-a", "-m", marker, "planted-14", &c]);
        needles.extend([c, "refs/heads/planted-7-".into(), git(&m.root, &["rev-parse", "planted-14"])]);
        // 8 a reflog file, 9 a file and 10 the index of the linked worktree.
        let gd = git_dir(&m.root);
        write_in(&gd.join("logs"), "planted-8", marker);
        let admin = fs::read_dir(gd.join("worktrees")).unwrap().next().expect("a linked worktree").unwrap().path();
        fs::write(admin.join("planted-9"), marker).unwrap();
        append(&admin.join("index"), &format!("{}\n", self.markers.content[0]));
        needles.extend(["planted-8".into(), "planted-9".into(), "worktrees".into()]);
        // 11 a commit, 12 a ref name and 13 a reflog file in the bare remote.
        let c = plant_commit(bare, marker);
        git(bare, &["update-ref", &format!("refs/heads/planted-12-{marker}"), &c]);
        write_in(&git_dir(bare).join("logs"), "planted-13", marker);
        needles.extend([c, "refs/heads/planted-12-".into(), "planted-13".into()]);
        assert_eq!(needles.len(), PLANTS);
        let (_, found) = self.scan();
        needles
            .iter()
            .map(|n| {
                found
                    .iter()
                    .find(|f| f.contains(n.as_str()))
                    .unwrap_or_else(|| panic!("the planted value at {n} was not found in {found:#?}"))
                    .clone()
            })
            .collect()
    }

    /// The workspace state folder of `s`: the name of each entry, and each file but the ones that S-C2 allows.
    fn state_folder_findings(&self, s: &Scanned) -> (Read, Vec<String>) {
        let root = s.m.paths.workspaces_dir().join(WS_ID);
        let sp = s.m.sp();
        let (mut read, mut found) = (Read::default(), Vec::new());
        for (path, is_file) in entries(&root) {
            found.extend(name_findings(&path, self.markers.all));
            if !is_file {
                continue;
            }
            let rel: Vec<String> = path.strip_prefix(&root).unwrap().iter().map(|c| c.to_string_lossy().into_owned()).collect();
            let rel: Vec<&str> = rel.iter().map(String::as_str).collect();
            let what = path.display().to_string();
            let bytes = read_file(&path);
            read.files += 1;
            match rel[..] {
                ["workspace.json"] => {
                    let markers: Vec<&str> = self.markers.all.iter().copied().filter(|m| !s.own_names.contains(m)).collect();
                    found.extend(text_findings(&what, &bytes, &markers));
                }
                _ if path == sp.state => found.extend(state_json_findings(&path, &bytes, &s.own_hosts, self.markers.all)),
                ["mail", "outbox", ..] | ["mail", "sync", "incoming", ..] | ["mail", "sync", "members.json"] => {}
                ["mail", key, "new" | "cur" | "tmp", _] if key != "sync" => {}
                _ => found.extend(text_findings(&what, &bytes, self.markers.all)),
            }
        }
        (read, found)
    }

    /// The git folder of `repo` (a checkout or a bare repository): see the module text.
    fn repo_findings(&self, repo: &Path) -> (Read, Vec<String>) {
        let (mut read, mut found) = (Read::default(), Vec::new());
        let all = git(repo, &["cat-file", "--batch-all-objects", "--batch-check=%(objecttype) %(objectname)"]);
        for id in all.lines().filter_map(|l| l.strip_prefix("tag ")) {
            let bytes = git_in(repo, &["cat-file", "tag", id], b"");
            found.extend(text_findings(&format!("{} tag {id}", repo.display()), bytes.as_bytes(), self.markers.all));
        }
        for id in all.lines().filter_map(|l| l.strip_prefix("commit ")) {
            let what = format!("{} commit {id}", repo.display());
            let text = git_in(repo, &["cat-file", "commit", id], b"");
            found.extend(text_findings(&what, text.as_bytes(), self.markers.all));
            if self.test_made.contains(id) {
                continue;
            }
            read.commits += 1;
            let (header, message) = text.split_once("\n\n").unwrap_or((&text, ""));
            if message.trim_end() != MESSAGE {
                found.push(format!("{what} has the message {message:?}, not {MESSAGE:?}"));
            }
            for role in ["author", "committer"] {
                if !header.lines().any(|l| l.starts_with(&format!("{role} {ZYGO_ID} "))) {
                    found.push(format!("{what} has no {role} {ZYGO_ID}"));
                }
            }
        }
        let refs = git(repo, &["for-each-ref", "--format=%(refname)"]);
        for r in refs.lines() {
            read.refs += 1;
            found.extend(text_findings(&format!("ref {r}"), r.as_bytes(), self.markers.all));
        }
        let head = plain(repo).args(["symbolic-ref", "-q", "HEAD"]).output().unwrap();
        found.extend(text_findings("HEAD", &head.stdout, self.markers.all));
        let gd = git_dir(repo);
        let (files, f) = files_findings(&gd.join("logs"), self.markers.all);
        read.files += files;
        found.extend(f);
        let admins = gd.join("worktrees");
        if admins.is_dir() {
            for (path, _) in entries(&admins).into_iter().filter(|(_, is_file)| *is_file) {
                let index = path.file_name().is_some_and(|n| n == "index");
                let markers = if index { self.markers.content } else { self.markers.all };
                read.files += 1;
                found.extend(text_findings(&path.display().to_string(), &read_file(&path), markers));
            }
        }
        (read, found)
    }
}

/// `repo/.git` for a checkout, `repo` for a bare repository.
fn git_dir(repo: &Path) -> PathBuf {
    let g = repo.join(".git");
    if g.is_dir() {
        g
    } else {
        repo.to_path_buf()
    }
}

/// The commits of a new `remote`, before any pass: the test commits to give [`Walk::new`].
pub fn seed(remote: &Remote) -> Vec<String> {
    commit_ids(&remote.bare)
}

/// The id of each commit object of `repo`, unreachable ones too.
fn commit_ids(repo: &Path) -> Vec<String> {
    git(repo, &["cat-file", "--batch-all-objects", "--batch-check=%(objecttype) %(objectname)"])
        .lines()
        .filter_map(|l| l.strip_prefix("commit ").map(str::to_string))
        .collect()
}

/// A commit on the empty tree with the message `message`, made by the test (author `t`); no ref names it.
fn plant_commit(repo: &Path, message: &str) -> String {
    let tree = git_in(repo, &["hash-object", "-t", "tree", "-w", "--stdin"], b"");
    git(repo, &["commit-tree", &tree, "-m", message])
}

/// Each entry under `root` (`root` not among them; links not followed) with whether it is a file. A `root` that does
/// not exist gives none; any other read error fails the scan with its path.
pub fn entries(root: &Path) -> Vec<(PathBuf, bool)> {
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => panic!("{}: the scan cannot read it ({e})", root.display()),
        Ok(_) => {}
    }
    let (mut out, mut todo) = (Vec::new(), vec![root.to_path_buf()]);
    while let Some(dir) = todo.pop() {
        let rd = fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", dir.display()));
        for e in rd {
            let e = e.unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", dir.display()));
            let kind = e.file_type().unwrap_or_else(|err| panic!("{}: the scan cannot read it ({err})", e.path().display()));
            if kind.is_dir() {
                todo.push(e.path());
            }
            out.push((e.path(), kind.is_file()));
        }
    }
    out.sort();
    out
}

/// The bytes of `path`; a read error fails the scan with the path.
fn read_file(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|e| panic!("{}: the scan cannot read it ({e})", path.display()))
}

/// The findings of each file under `root` for `markers`: its path below `root` and its bytes. Returns the count of files.
pub fn files_findings(root: &Path, markers: &[&str]) -> (usize, Vec<String>) {
    let (mut n, mut found) = (0, Vec::new());
    for (path, is_file) in entries(root) {
        found.extend(name_findings(&path, markers));
        if is_file {
            n += 1;
            found.extend(text_findings(&path.display().to_string(), &read_file(&path), markers));
        }
    }
    (n, found)
}

/// The markers in the name of the entry `path` and, for a link, in its target.
fn name_findings(path: &Path, markers: &[&str]) -> Vec<String> {
    let mut bytes = path.file_name().unwrap().as_encoded_bytes().to_vec();
    if fs::symlink_metadata(path).unwrap().file_type().is_symlink() {
        bytes.push(b'\n');
        bytes.extend(fs::read_link(path).unwrap().as_os_str().as_encoded_bytes());
    }
    text_findings(&format!("name of {}", path.display()), &bytes, markers)
}

/// One finding for each marker of `markers` that `bytes` hold (not one for each occurrence). The text is the lossy
/// UTF-8 of the bytes: an ASCII marker is in the text exactly when it is in the bytes.
pub fn text_findings(what: &str, bytes: &[u8], markers: &[&str]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    markers.iter().filter(|m| text.contains(**m)).map(|m| format!("{what} holds {m}")).collect()
}

/// `mail/sync/state.json`: each key of `pushed` and `pending` that is not `registry/<h>.json` or `ack/<h>.json` with
/// `h` in `own_hosts` is a finding (S§7.5); the rest is scanned for `markers`.
fn state_json_findings(path: &Path, bytes: &[u8], own_hosts: &[&str], markers: &[&str]) -> Vec<String> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_else(|e| panic!("{}: not JSON ({e})", path.display()));
    let what = path.display().to_string();
    let own = |k: &str| own_hosts.iter().any(|h| k == format!("registry/{h}.json") || k == format!("ack/{h}.json"));
    let mut found = Vec::new();
    let obj = v.as_object_mut().unwrap();
    for field in ["pushed", "pending"] {
        if let Some(serde_json::Value::Object(m)) = obj.remove(field) {
            found.extend(m.keys().filter(|k| !own(k)).map(|k| format!("{what} key {k} of {field} is not an own file")));
        }
    }
    found.extend(text_findings(&what, &serde_json::to_vec(&v).unwrap(), markers));
    found
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    fs::OpenOptions::new().create(true).append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

fn edit_json(path: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    f(&mut v);
    fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
}

/// The file `dir/name` with `text`; `dir` is made when it is missing.
fn write_in(dir: &Path, name: &str, text: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}
