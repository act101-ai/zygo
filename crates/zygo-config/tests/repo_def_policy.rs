//! The verification policy: the default-branch read, the approval rows and the policy in force
//! (VG§6.1-VG§6.3, VG§14 items 1, 2, 3 and 6).
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use zygo_config::repo_def::{
    self, approve_policy_in as approve, approved_policy_in as approved, policy_in_force, read_default_policy, DefaultPolicy, GitRunner, InForce,
    Policy, PolicyRow, Read, Stored, SystemGit, Use, POLICY_MAX, POLICY_PATH,
};

const MAIN: &str = "refs/remotes/origin/main";
const ID: &str = "3f9a1c0d5e7b2a46";
const ID2: &str = "0123456789abcdef";
const A: &[u8] = b"[meta]\nschema_version = 1\n# A\n";
const B: &[u8] = b"[meta]\nschema_version = 1\n# B\n";
const WS: &[u8] = b"version = 1\n";

/// `git -C <dir> <args>` with no user or system config, no signing and a fixed identity; returns stdout trimmed.
fn git(dir: &Path, args: &[&str]) -> String {
    let empty = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let o = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", empty)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "core.autocrlf=false", "-C"])
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("git on PATH");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

/// [`SystemGit`] with no time limit that a loaded test machine could reach; records each call.
#[derive(Default)]
struct Rec(std::cell::RefCell<Vec<Vec<String>>>);

impl GitRunner for Rec {
    fn git(&self, top: &Path, args: &[&str], _: Instant) -> Result<Output, String> {
        self.0.borrow_mut().push(args.iter().map(|a| a.to_string()).collect());
        SystemGit.git(top, args, Instant::now() + Duration::from_secs(60))
    }
}

struct Fails;

impl GitRunner for Fails {
    fn git(&self, _: &Path, _: &[&str], _: Instant) -> Result<Output, String> {
        Err("tool not found".into())
    }
}

/// A repository with no remote: the default branch is `main`.
struct Fx {
    t: tempfile::TempDir,
    r: PathBuf,
}

impl Fx {
    fn new(files: &[(&str, &[u8])]) -> Fx {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("r");
        git(t.path(), &["init", "-q", "-b", "main", r.to_str().unwrap()]);
        let f = Fx { t, r };
        f.commit(files);
        f
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let p = self.r.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    fn commit(&self, files: &[(&str, &[u8])]) -> String {
        for (path, bytes) in files {
            self.write(path, bytes);
        }
        git(&self.r, &["add", "-A"]);
        git(&self.r, &["commit", "-q", "--allow-empty", "-m", "c"]);
        git(&self.r, &["rev-parse", "HEAD"])
    }

    fn store(&self) -> PathBuf {
        self.t.path().join("approvals.toml")
    }

    fn read(&self) -> DefaultPolicy {
        read_default_policy(&self.r, &Rec::default())
    }

    fn policy(&self) -> Policy {
        match self.read() {
            DefaultPolicy::Found { policy, .. } => policy,
            other => panic!("{other:?}"),
        }
    }

    /// Approves the policy that the default branch holds now.
    fn approve(&self) -> Policy {
        let p = self.policy();
        approve(&self.store(), ID, &p.digest, &p.commit).unwrap();
        p
    }

    fn in_force(&self) -> InForce {
        policy_in_force(&self.r, ID, &self.store(), &Rec::default())
    }
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn row(id: &str, digest: &str, commit: &str) -> String {
    format!("[[verification]]\nid = \"{id}\"\ndigest = \"{digest}\"\ncommit = \"{commit}\"\n")
}

fn why(r: DefaultPolicy) -> String {
    match r {
        DefaultPolicy::Invalid { why, commit, full_ref } => {
            assert_eq!(commit.len(), 40);
            assert_eq!(full_ref.as_deref(), Some("refs/heads/main"));
            why
        }
        other => panic!("{other:?}"),
    }
}

fn unreadable(r: InForce) -> String {
    match r {
        InForce::Unreadable { why } => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn found_reads_the_bytes_and_their_plain_sha256() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    let commit = git(&f.r, &["rev-parse", "HEAD"]);
    assert_eq!(f.read(), DefaultPolicy::Found { full_ref: "refs/heads/main".into(), policy: Policy { bytes: A.to_vec(), digest: sha(A), commit } });
    assert_eq!(POLICY_PATH, ".zygo/verification.toml");
    assert_eq!(POLICY_MAX, 65536);
}

#[test]
fn reads_origin_head_not_the_working_tree() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    let c = f.t.path().join("c");
    git(f.t.path(), &["clone", "-q", "r", "c"]);
    fs::write(c.join(POLICY_PATH), B).unwrap();
    match read_default_policy(&c, &Rec::default()) {
        DefaultPolicy::Found { full_ref, policy } => assert_eq!((full_ref.as_str(), policy.bytes), (MAIN, A.to_vec())),
        other => panic!("{other:?}"),
    }
}

#[test]
fn no_policy_is_absent_and_a_git_failure_is_unread() {
    let f = Fx::new(&[("README", b"r")]);
    assert_eq!(f.read(), DefaultPolicy::Absent { full_ref: Some("refs/heads/main".into()) });
    f.commit(&[(".zygo/workspace.toml", WS)]);
    assert_eq!(f.read(), DefaultPolicy::Absent { full_ref: Some("refs/heads/main".into()) });
    assert!(matches!(read_default_policy(&f.r, &Fails), DefaultPolicy::Unread { why } if why == "git symbolic-ref: tool not found"));
}

/// VG-G7: a `.zygo` that is not a folder holds no policy.
#[test]
fn a_dot_zygo_file_on_the_default_branch_is_absent() {
    let f = Fx::new(&[(".zygo", b"x")]);
    assert_eq!(f.read(), DefaultPolicy::Absent { full_ref: Some("refs/heads/main".into()) });
}

#[test]
fn schema_version_must_be_the_integer_one() {
    for text in ["", "[meta]\n", "schema_version = 1\n", "meta = 1\n", "[meta]\nschema_version = 2\n", "[meta]\nschema_version = \"1\"\n"] {
        let f = Fx::new(&[(POLICY_PATH, text.as_bytes())]);
        assert_eq!(why(f.read()), ".zygo/verification.toml: [meta] schema_version must be the integer 1", "{text:?}");
    }
}

#[test]
fn a_toml_error_gives_position_and_message_but_no_source_line() {
    let f = Fx::new(&[(POLICY_PATH, b"[meta]\nschema_version = 1\nsecretword = = 3\n")]);
    let w = why(f.read());
    assert!(w.starts_with(".zygo/verification.toml: TOML parse error at line 3, column "), "{w}");
    assert!(!w.contains("secretword") && !w.contains('\n'), "{w}");
}

#[test]
fn not_utf8_and_oversized_are_invalid() {
    let f = Fx::new(&[(POLICY_PATH, b"\xff\xfe")]);
    assert_eq!(why(f.read()), ".zygo/verification.toml is not UTF-8");
    let mut big = A.to_vec();
    big.resize(POLICY_MAX as usize, b'#');
    f.commit(&[(POLICY_PATH, &big)]);
    assert_eq!(f.policy().bytes, big);
    big.push(b'#');
    f.commit(&[(POLICY_PATH, &big)]);
    assert_eq!(why(f.read()), ".zygo/verification.toml is larger than 65536 bytes");
}

#[cfg(unix)]
#[test]
fn a_symlink_is_invalid_and_does_not_affect_the_workspace() {
    let f = Fx::new(&[(".zygo/workspace.toml", WS), ("real.toml", A)]);
    std::os::unix::fs::symlink("../real.toml", f.r.join(POLICY_PATH)).unwrap();
    f.commit(&[]);
    assert_eq!(why(f.read()), ".zygo/verification.toml is not a regular file");
    assert!(matches!(repo_def::read_default(&f.r, &Rec::default()), Read::Found { .. }));
}

#[test]
fn an_invalid_file_of_one_kind_does_not_stop_the_other() {
    // An invalid workspace file (not UTF-8), a valid policy.
    let f = Fx::new(&[(".zygo/workspace.toml", b"\xff"), (POLICY_PATH, A)]);
    assert!(matches!(repo_def::read_default(&f.r, &Rec::default()), Read::Invalid { .. }));
    assert_eq!(f.policy().bytes, A);
    // An invalid policy, a valid workspace file.
    f.commit(&[(".zygo/workspace.toml", WS), (POLICY_PATH, b"\xff")]);
    assert!(matches!(repo_def::read_default(&f.r, &Rec::default()), Read::Found { .. }));
}

#[test]
fn the_policy_is_not_an_ignored_entry_and_alone_leaves_the_workspace_absent() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    assert_eq!(repo_def::read_default(&f.r, &Rec::default()), Read::Absent { full_ref: Some("refs/heads/main".into()) });
    f.commit(&[(".zygo/workspace.toml", WS), (".zygo/README", b"r")]);
    match repo_def::read_default(&f.r, &Rec::default()) {
        Read::Found { files } => assert_eq!(files.ignored, [".zygo/README"]),
        other => panic!("{other:?}"),
    }
}

/// VG§14 item 1.
#[test]
fn a_policy_change_keeps_the_workspace_digest_and_approval() {
    let f = Fx::new(&[(".zygo/workspace.toml", WS), (POLICY_PATH, A)]);
    let store = f.store();
    let Use::NotApproved { digest, .. } = repo_def::check_default(&f.r, ID, &store, &Rec::default()) else { panic!("not approved yet") };
    repo_def::approve_workspace_in(&store, ID, &digest).unwrap();
    f.commit(&[(POLICY_PATH, B)]);
    match repo_def::check_default(&f.r, ID, &store, &Rec::default()) {
        Use::Approved { pin, .. } => assert_eq!(pin.digest, digest),
        other => panic!("{other:?}"),
    }
}

/// VG§14 item 2: B is approved after A, so A is not in force, also with `origin/HEAD` on a branch that holds A.
#[test]
fn the_last_approval_is_in_force_whatever_origin_head_points_to() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    let a = f.approve();
    f.commit(&[(POLICY_PATH, B)]);
    let b = f.approve();
    git(&f.r, &["update-ref", "refs/remotes/origin/old", &a.commit]);
    git(&f.r, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/old"]);
    assert_eq!(f.policy().bytes, A, "fixture: the default branch gives A");
    let rec = Rec::default();
    assert_eq!(policy_in_force(&f.r, ID, &f.store(), &rec), InForce::Approved(b));
    for call in rec.0.borrow().iter() {
        assert!(call[0] != "symbolic-ref" && !call.iter().any(|a| a.starts_with("refs/")), "{call:?}");
    }
}

/// VG§14 item 3 (the doctor line is not part of this crate), and a deleted policy (VG§6.3).
#[test]
fn a_new_or_deleted_default_policy_does_not_change_the_policy_in_force() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    assert_eq!(f.in_force(), InForce::None);
    let a = f.approve();
    f.commit(&[(POLICY_PATH, B)]);
    assert_ne!(f.policy().digest, a.digest);
    assert_eq!(f.in_force(), InForce::Approved(a.clone()));
    git(&f.r, &["rm", "-q", POLICY_PATH]);
    f.commit(&[]);
    assert_eq!(f.in_force(), InForce::Approved(a));
}

/// VG§14 item 6.
#[test]
fn a_gone_commit_is_unreadable_and_no_other_policy_is_used() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    let a = f.approve();
    approve(&f.store(), ID, &a.digest, &"1".repeat(40)).unwrap();
    let w = unreadable(f.in_force());
    assert!(w.starts_with("commit 111111111111: "), "{w}");
}

#[test]
fn a_digest_mismatch_git_failure_or_bad_store_is_unreadable() {
    let f = Fx::new(&[(POLICY_PATH, A)]);
    let a = f.approve();
    approve(&f.store(), ID, &sha(B), &a.commit).unwrap();
    assert!(unreadable(f.in_force()).contains("digest"));
    f.approve();
    assert_eq!(policy_in_force(&f.r, ID, &f.store(), &Rec::default()), InForce::Approved(a));
    assert!(unreadable(policy_in_force(&f.r, ID, &f.store(), &Fails)).contains("tool not found"));
    fs::write(f.store(), "not toml =").unwrap();
    unreadable(f.in_force());
}

#[test]
fn approving_older_bytes_again_appends_a_new_last_row() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("sub/approvals.toml");
    let (a, b) = (sha(A), sha(B));
    let c = "a".repeat(40);
    assert_eq!(approved(&file, ID), Ok(None));
    assert_eq!(approve(&file, ID, &a, &c).unwrap(), Stored::Added);
    assert_eq!(fs::read_to_string(&file).unwrap(), row(ID, &a, &c));
    assert_eq!(approve(&file, ID, &a, &c).unwrap(), Stored::AlreadyPresent);
    assert_eq!(approve(&file, ID, &b, &c).unwrap(), Stored::Added);
    assert_eq!(approve(&file, ID2, &a, &c).unwrap(), Stored::Added);
    assert_eq!(approve(&file, ID, &b, &c).unwrap(), Stored::AlreadyPresent);
    assert_eq!(approve(&file, ID, &a, &c).unwrap(), Stored::Added);
    assert_eq!(fs::read_to_string(&file).unwrap(), [row(ID, &a, &c), row(ID, &b, &c), row(ID2, &a, &c), row(ID, &a, &c)].join("\n"));
    assert_eq!(approved(&file, ID), Ok(Some(PolicyRow { digest: a.clone(), commit: c.clone() })));
    // The same digest at another commit is a new row.
    assert_eq!(approve(&file, ID, &a, &"b".repeat(64)).unwrap(), Stored::Added);
}

#[test]
fn a_malformed_last_row_never_falls_back() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("approvals.toml");
    let (a, c) = (sha(A), "a".repeat(40));
    let good = row(ID, &a, &c);
    for last in [
        row(ID, "short", &c),
        row(ID, &a, "HEAD"),
        format!("[[verification]]\nid = \"{ID}\"\ndigest = \"{a}\"\n"),
        format!("[[verification]]\ndigest = \"{a}\"\ncommit = \"{c}\"\n"),
        row("3F9A1C0D5E7B2A46", &a, &c),
    ] {
        fs::write(&file, format!("{good}{last}")).unwrap();
        assert!(approved(&file, ID).is_err(), "{last}");
        // A new approval repairs it.
        assert_eq!(approve(&file, ID, &a, &c).unwrap(), Stored::Added, "{last}");
        assert!(approved(&file, ID).unwrap().is_some(), "{last}");
    }
    // A bad row of another workspace does not count.
    fs::write(&file, format!("{good}{}", row(ID2, "short", &c))).unwrap();
    assert!(approved(&file, ID).unwrap().is_some());
}

#[test]
fn bad_input_and_a_bad_file_write_nothing() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("approvals.toml");
    let (a, c) = (sha(A), "a".repeat(40));
    assert!(approve(&file, "x", &a, &c).is_err());
    assert!(approve(&file, ID, "x", &c).is_err());
    assert!(approve(&file, ID, &a, "main").is_err());
    assert!(!file.exists());
    for text in ["not toml =", "verification = 1\n", "verification = []\n"] {
        fs::write(&file, text).unwrap();
        assert!(approve(&file, ID, &a, &c).is_err(), "{text}");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    fs::write(&file, "not toml =").unwrap();
    assert!(approved(&file, ID).is_err());
    assert!(approved(t.path(), ID).is_err(), "a directory is unreadable, not missing");
}

#[test]
fn an_old_approvals_file_still_reads_and_keeps_every_byte() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("approvals.toml");
    let (a, c) = (sha(A), "a".repeat(40));
    let before =
        format!("# mine\n[[approval]]\nmarketplace = \"m\"\nplugin = \"p\"\ndigest = \"{a}\"\n[[workspace]]\nid = \"{ID}\"\ndigest = \"{a}\"");
    fs::write(&file, &before).unwrap();
    assert_eq!(approved(&file, ID), Ok(None));
    assert_eq!(approve(&file, ID, &a, &c).unwrap(), Stored::Added);
    assert_eq!(fs::read_to_string(&file).unwrap(), format!("{before}\n\n{}", row(ID, &a, &c)));
    assert!(repo_def::is_workspace_approved_in(&file, ID, &a));
}
