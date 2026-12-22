//! VG§6.4, VG§6.5 and VG§10.2: the approval of the verification policy with `zygo workspace approve`, and the
//! `verification` lines of `zygo doctor` (acceptance items 1-6 of VG§14 as they apply to the verb and doctor).
mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use zygo::cmd::doctor::verification_lines;
use zygo_config::repo_def::{approve_policy_in, approved_policy_in, check_default, read_default_policy, DefaultPolicy, SystemGit, Use};
use zygo_core::session_dir::SessionDir;
use zygo_work::repo::checkout;
use zygo_workspace::identity::workspace_id;

const WS: &str = ".zygo/workspace.toml";
const POLICY: &str = ".zygo/verification.toml";
const MIN: &str = "version = 1\n";
const A: &str =
    "[meta]\nschema_version = 1\nadr = \"docs/adr/0001.md\"\n[[runners]]\nid = \"rust\"\nroots = [\"crates\"]\nfull_cmd = \"cargo test\"\n";
const B: &str = "[meta]\nschema_version = 1\nadr = \"docs/adr/0001.md\"\n[[runners]]\nid = \"rust\"\nroots = [\"crates\"]\nfull_cmd = \"true\"\n";
const LAST: &str = "this list can be incomplete; read the difference";
const Q_WS: &str = "approve these workspace files? [y/N] ";
const Q_POLICY: &str = "approve this verification policy? [y/N] ";
const WAITS: &str = "a verification policy waits for approval; run zygo workspace approve --verification";
const NO_POLICY_ANSWER: &str = "not approved; run zygo workspace approve --verification";
const REFUSED: &str = "zygo: approval is not available inside an agent session; run it in your own shell: zygo workspace approve";
const USAGE: &str = "zygo workspace: usage: workspace approve [--verification] [--yes] [--digest <hex>]";

static LIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn no_config() -> &'static str {
    if cfg!(windows) {
        "NUL"
    } else {
        "/dev/null"
    }
}

fn git_cmd(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.env("GIT_CONFIG_GLOBAL", no_config())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TEMPLATE_DIR", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "core.autocrlf=false", "-C"])
        .arg(dir)
        .args(args);
    c
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = git_cmd(dir, args).stdin(Stdio::null()).output().expect("git on PATH");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

fn commit_files(dir: &Path, ents: &[(&str, &[u8])]) {
    for (path, bytes) in ents {
        let mut child = git_cmd(dir, &["hash-object", "-w", "--stdin"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("git on PATH");
        common::write_stdin(child.stdin.take().unwrap(), bytes);
        let oid = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
        git(dir, &["update-index", "--add", "--cacheinfo", &format!("100644,{},{path}", oid.trim())]);
    }
    git(dir, &["commit", "-q", "--allow-empty", "-m", "c"]);
}

struct Fx {
    t: tempfile::TempDir,
    w: PathBuf,
    c: PathBuf,
}

impl Fx {
    fn home(&self) -> PathBuf {
        self.t.path().join("home")
    }

    fn approvals(&self) -> PathBuf {
        if cfg!(windows) {
            self.home().join("zygo/approvals.toml")
        } else {
            self.home().join(".local/share/zygo/approvals.toml")
        }
    }

    /// A new commit on `origin/main` of the clone.
    fn push(&self, ents: &[(&str, &[u8])]) {
        commit_files(&self.w, ents);
        git(&self.w, &["push", "-q", "origin", "main"]);
        git(&self.c, &["fetch", "-q"]);
    }

    fn id(&self) -> String {
        workspace_id(&checkout(&self.c, Instant::now() + Duration::from_secs(60)).unwrap().common_dir)
    }

    fn head(&self) -> String {
        git(&self.c, &["rev-parse", "refs/remotes/origin/main"])
    }

    /// The digest of the policy on the default branch.
    fn policy(&self) -> String {
        match read_default_policy(&self.c, &SystemGit) {
            DefaultPolicy::Found { policy, .. } => policy.digest,
            o => panic!("no policy: {o:?}"),
        }
    }

    fn workspace(&self) -> String {
        match check_default(&self.c, &self.id(), &self.t.path().join("none.toml"), &SystemGit) {
            Use::NotApproved { digest, .. } => digest,
            u => panic!("not NotApproved: {u:?}"),
        }
    }

    fn row(&self) -> Option<(String, String)> {
        approved_policy_in(&self.approvals(), &self.id()).unwrap().map(|r| (r.digest, r.commit))
    }

    fn workspace_stored(&self) -> bool {
        std::fs::read_to_string(self.approvals()).is_ok_and(|s| s.contains("[[workspace]]"))
    }

    /// (exit code, stdout, stderr) of `zygo workspace approve <args>`.
    fn run(&self, args: &[&str], stdin: &str) -> (i32, String, String) {
        self.run_env(args, stdin, &[])
    }

    fn run_env(&self, args: &[&str], stdin: &str, extra: &[(&str, &str)]) -> (i32, String, String) {
        let h = self.home();
        std::fs::create_dir_all(&h).unwrap();
        std::fs::write(h.join("config.toml"), common::NO_MARKETPLACE).unwrap();
        let mut c = Command::new(env!("CARGO_BIN_EXE_zygo"));
        c.args(["workspace", "approve"]).args(args).current_dir(&self.c);
        common::scratch_home(&mut c, &h);
        c.env_remove("ZYGO_SESSION_DIR").env_remove("ZYGO_SESSION").env_remove("ZYGO_WORKSPACE").env_remove("TMUX");
        c.env("GIT_CONFIG_GLOBAL", no_config()).env("GIT_CONFIG_NOSYSTEM", "1").envs(extra.iter().copied());
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().expect("zygo binary");
        common::write_stdin(child.stdin.take().unwrap(), stdin.as_bytes());
        let Output { status, stdout, stderr } = child.wait_with_output().unwrap();
        (status.code().unwrap(), String::from_utf8(stdout).unwrap(), String::from_utf8(stderr).unwrap())
    }

    fn ok(&self, args: &[&str], stdin: &str) -> (String, String) {
        let (code, out, err) = self.run(args, stdin);
        assert_eq!(code, 0, "{args:?}: {out}\n{err}");
        (out, err)
    }

    fn doctor(&self) -> Vec<String> {
        self.doctor_in(None, std::env::var_os("PATH").as_deref())
    }

    fn doctor_in(&self, session: Option<&SessionDir>, path: Option<&std::ffi::OsStr>) -> Vec<String> {
        verification_lines(&self.c, &self.approvals(), &self.t.path().join("cache/workspaces"), session, path, &SystemGit)
    }
}

fn fx(ents: &[(&str, &[u8])]) -> Fx {
    let t = tempfile::tempdir().unwrap();
    let (o, w) = (t.path().join("o.git"), t.path().join("w"));
    git(t.path(), &["init", "-q", "--bare", "-b", "main", o.to_str().unwrap()]);
    git(t.path(), &["init", "-q", "-b", "main", w.to_str().unwrap()]);
    commit_files(&w, &[("README", b"seed")]);
    if !ents.is_empty() {
        commit_files(&w, ents);
    }
    git(&w, &["remote", "add", "origin", "../o.git"]);
    git(&w, &["push", "-q", "origin", "main"]);
    git(t.path(), &["clone", "-q", "--no-checkout", "o.git", "c"]);
    let c = t.path().join("c");
    Fx { t, w, c }
}

fn both() -> Fx {
    fx(&[(WS, MIN.as_bytes()), (POLICY, A.as_bytes())])
}

fn only_policy() -> Fx {
    fx(&[(POLICY, A.as_bytes())])
}

fn short(d: &str) -> &str {
    &d[..12]
}

#[test] // VG§6.4 row 1: two questions, workspace first; each combination of the answers
fn plain_form_asks_two_questions_in_each_combination() {
    let _g = serial();
    for (stdin, ws, policy) in
        [("y\ny\n", true, true), ("y\nn\n", true, false), ("n\ny\n", false, true), ("n\nn\n", false, false), ("", false, false)]
    {
        let f = both();
        let (d, w) = (f.policy(), f.workspace());
        let (out, err) = f.ok(&[], stdin);
        let (first, second) = (err.find(Q_WS).expect("workspace question"), err.find(Q_POLICY).expect("policy question"));
        assert!(first < second, "{err}");
        assert_eq!(f.workspace_stored(), ws, "{stdin:?}: {out}");
        assert_eq!(f.row(), policy.then(|| (d.clone(), f.head())), "{stdin:?}: {out}");
        let ws_line = if ws { format!("approved {w}\n") } else { "not approved; run zygo workspace approve\n".into() };
        let policy_line = if policy { format!("approved verification policy {d}\n") } else { format!("{NO_POLICY_ANSWER}\n") };
        assert!(out.starts_with(&ws_line) && out.ends_with(&policy_line), "{stdin:?}: {out}");
    }
}

#[test] // VG§6.5: the listing of a first approval; VG§6.4: no question when no approval is due
fn listing_of_the_first_approval_and_no_question_when_approved() {
    let _g = serial();
    let f = only_policy();
    let d = f.policy();
    let (out, err) = f.ok(&[], "y\n");
    assert!(!err.contains(Q_WS), "{err}");
    let head =
        format!("ref: refs/remotes/origin/main\ncommit: {}\ndigest: {d}\n.zygo/verification.toml ({} bytes):\n    [meta]\n", f.head(), A.len());
    assert!(err.starts_with("folder: ") && err.contains(&head), "{err}");
    assert!(err.ends_with(&format!("    full_cmd = \"cargo test\"\ndecision record: docs/adr/0001.md\n{Q_POLICY}")), "{err}");
    assert!(!err.contains(LAST), "no policy in force, no list: {err}");
    assert_eq!(out, format!("approved verification policy {d}\n"));
    for args in [&[][..], &["--verification"], &["--yes"], &["--verification", "--yes"]] {
        let (out, err) = f.ok(args, "");
        assert_eq!((out, err.as_str()), (format!("verification policy already approved ({d})\n"), ""), "{args:?}");
    }
}

#[test] // acceptance item 4: `--yes` alone does not approve a policy
fn yes_alone_approves_the_workspace_only() {
    let _g = serial();
    let f = both();
    let w = f.workspace();
    let (out, err) = f.ok(&["--yes"], "y\n");
    assert!(out.contains(&format!("approved {w}\n")) && out.ends_with(&format!("{WAITS}\n")), "{out}");
    assert!(!out.contains("verification.toml (") && err.is_empty(), "{out}{err}");
    assert_eq!(f.row(), None);
    // Only a policy: not an error, and nothing is approved.
    let f = only_policy();
    let (out, err) = f.ok(&["--yes"], "y\n");
    assert_eq!((out, err.as_str()), (format!("{WAITS}\n"), ""));
    assert_eq!(f.row(), None);
}

#[test] // VG§6.4: `--digest` without `--verification` is the workspace digest, and no policy is approved
fn digest_without_verification_approves_no_policy() {
    let _g = serial();
    let f = both();
    let w = f.workspace();
    let (out, err) = f.ok(&["--digest", &w], "y\ny\n");
    assert!(!err.contains(Q_POLICY) && out.ends_with(&format!("{WAITS}\n")), "{out}{err}");
    assert!(f.workspace_stored());
    assert_eq!(f.row(), None);
    let (code, _, err) = f.run(&["--yes", "--digest", &f.policy()], "");
    assert_eq!(code, 1);
    assert!(err.starts_with("zygo: the workspace files changed: "), "{err}");
}

#[test] // VG§6.4 rows 2 and 4
fn verification_forms_approve_the_policy_only() {
    let _g = serial();
    let f = both();
    let d = f.policy();
    let (out, err) = f.ok(&["--verification"], "n\n");
    assert!(err.ends_with(Q_POLICY) && !err.contains(Q_WS), "{err}");
    assert_eq!(out, format!("{NO_POLICY_ANSWER}\n"));
    assert_eq!(f.row(), None);

    let other = "a".repeat(64);
    let (code, _, err) = f.run(&["--verification", "--yes", "--digest", &other], "");
    assert_eq!((code, err), (1, format!("zygo: the verification policy changed: its digest is {d}, not {other}; nothing approved\n")));
    assert_eq!(f.row(), None);

    let (out, err) = f.ok(&["--verification", "--yes", "--digest", &d.to_ascii_uppercase()], "");
    assert!(out.starts_with("folder: ") && out.ends_with(&format!("approved verification policy {d}\n")) && err.is_empty(), "{out}{err}");
    assert_eq!(f.row(), Some((d, f.head())));
    assert!(!f.workspace_stored());

    let (code, _, err) = f.run(&["--verification", "--verification"], "");
    assert_eq!((code, err), (2, format!("{USAGE}\n")));
}

#[test] // acceptance item 4: refused inside an agent session
fn the_policy_approval_is_refused_in_an_agent_session() {
    let _g = serial();
    let f = both();
    for args in [&["--verification"][..], &["--verification", "--yes"], &[]] {
        let (code, out, err) = f.run_env(args, "y\ny\n", &[("ZYGO_SESSION_DIR", "/nowhere")]);
        assert_eq!((code, out.as_str(), err), (1, "", format!("{REFUSED}\n")), "{args:?}");
        assert!(!f.approvals().exists());
    }
}

#[test] // VG§6.4: one kind absent is not an error; neither kind keeps today's error
fn neither_kind_and_no_policy() {
    let _g = serial();
    let f = fx(&[]);
    let (code, _, err) = f.run(&[], "");
    assert_eq!((code, err.as_str()), (1, "zygo: this repository has no workspace files at refs/remotes/origin/main\n"));
    let (code, _, err) = f.run(&["--verification"], "");
    assert_eq!((code, err.as_str()), (1, "zygo: this repository has no verification policy at refs/remotes/origin/main\n"));
    assert!(f.doctor().is_empty(), "acceptance item 14");
}

#[test] // an invalid file of one kind does not stop the approval of the other kind, and it is shown
fn an_invalid_kind_is_shown_and_the_other_is_approved() {
    let _g = serial();
    let f = fx(&[(WS, MIN.as_bytes()), (POLICY, b"[meta]\nschema_version = 2\n")]);
    let (out, err) = f.ok(&["--yes"], "");
    let line = "zygo: this repository's verification policy (refs/remotes/origin/main) is invalid (.zygo/verification.toml: [meta] schema_version must be the integer 1); nothing approved from it\n";
    assert!(err == line && out.contains("approved "), "{out}{err}");
    assert!(f.workspace_stored());

    let f = fx(&[(WS, b"version = 9\n"), (POLICY, A.as_bytes())]);
    let (out, err) = f.ok(&[], "y\n");
    assert!(err.starts_with("zygo: this repository's workspace files (refs/remotes/origin/main) are invalid (") && err.contains(Q_POLICY), "{err}");
    assert!(!err.contains(Q_WS) && !f.workspace_stored(), "{err}");
    assert_eq!(f.row(), Some((f.policy(), f.head())), "{out}");

    // Invalid on the only kind: exit 1.
    let f = fx(&[(POLICY, b"not toml =")]);
    for args in [&[][..], &["--verification"]] {
        let (code, _, err) = f.run(args, "y\n");
        assert_eq!(code, 1, "{args:?}: {err}");
        assert!(err.contains("verification policy (refs/remotes/origin/main) is invalid (") && err.ends_with("; nothing approved\n"), "{err}");
    }
}

#[test] // acceptance items 1, 3 and 5
fn a_new_policy_waits_and_a_true_command_is_listed() {
    let _g = serial();
    let f = both();
    let (w, a) = (f.workspace(), f.policy());
    f.ok(&[], "y\ny\n");
    assert_eq!(f.doctor(), [format!("verification: approved ({})", short(&a))]);
    let first = f.head();
    f.push(&[(POLICY, B.as_bytes())]);
    // Item 1: the workspace digest and its approval do not change.
    assert_eq!(f.workspace(), w);
    let (out, _) = f.ok(&["--yes"], "");
    assert_eq!(out, format!("workspace files already approved ({w})\n{WAITS}\n"));
    // Item 3: the old policy stays in force.
    assert_eq!(f.row(), Some((a.clone(), first)));
    assert_eq!(f.doctor(), [format!("verification: approved ({}); a newer policy waits for approval", short(&a))]);
    // Item 5.
    let (_, err) = f.ok(&["--verification"], "n\n");
    let list =
        format!("changes that make the gate weaker:\n  changed test command of runner rust (full_cmd): \"cargo test\" -> \"true\"\n  {LAST}\n");
    let diff = format!(
        "difference from the approved policy ({}):\n    - full_cmd = \"cargo test\"\n    + full_cmd = \"true\"\n.zygo/verification.toml (",
        short(&a)
    );
    assert!(err.contains(&format!("{list}{diff}")), "{err}");
}

#[test] // acceptance item 2: after A then B, A is not in force, also with `origin/HEAD` on a branch that holds A
fn an_older_approved_policy_is_not_in_force() {
    let _g = serial();
    let f = only_policy();
    let a = f.policy();
    git(&f.w, &["push", "-q", "origin", "main:old"]);
    f.ok(&["--verification", "--yes"], "");
    f.push(&[(POLICY, B.as_bytes())]);
    let b = f.policy();
    f.ok(&["--verification", "--yes"], "");
    git(&f.c, &["fetch", "-q"]);
    git(&f.c, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/old"]);
    assert_eq!(f.policy(), a);
    assert_eq!(f.doctor(), [format!("verification: approved ({}); a newer policy waits for approval", short(&b))]);
    // To approve older bytes again adds a new last row.
    let (_, err) = f.ok(&["--verification"], "y\n");
    assert!(err.contains(Q_POLICY), "{err}");
    assert_eq!(f.row().unwrap().0, a);
}

#[test] // acceptance item 6, and the state "policy not approved"
fn doctor_states_of_a_policy_that_is_not_readable_or_gone() {
    let _g = serial();
    let f = only_policy();
    let d = f.policy();
    assert_eq!(f.doctor(), ["verification: policy not approved; run zygo workspace approve --verification"]);
    std::fs::create_dir_all(f.approvals().parent().unwrap()).unwrap();
    approve_policy_in(&f.approvals(), &f.id(), &d, &"f".repeat(40)).unwrap();
    assert_eq!(f.doctor(), ["verification: the approved policy cannot be read; run zygo workspace approve --verification"]);
    // The same digest is due again: its old bytes cannot be read, so there is no list.
    let (_, err) = f.ok(&["--verification"], "y\n");
    assert!(err.contains("the approved policy cannot be read (") && err.contains("; read the whole file\n.zygo/verification.toml ("), "{err}");
    assert_eq!(f.row(), Some((d.clone(), f.head())));
    git(&f.w, &["rm", "-q", "--cached", POLICY]);
    f.push(&[]);
    assert_eq!(f.doctor(), [format!("verification: approved ({}), but it is no longer on the default branch", short(&d))]);
    assert!(f.doctor().iter().all(|l| !l.contains("act101")));
}

#[test] // VG§10.2: the second line, for a real fault of a policy in force
fn doctor_names_a_missing_runtime_or_python() {
    let _g = serial();
    let f = only_policy();
    let session = SessionDir::new(f.t.path().join("session"));
    std::fs::create_dir_all(&session.root).unwrap();
    let none = std::ffi::OsStr::new("");
    // No policy in force: no second line.
    assert_eq!(f.doctor_in(Some(&session), Some(none)).len(), 1);
    f.ok(&["--verification"], "y\n");
    let approved = format!("verification: approved ({})", short(&f.policy()));
    const RUNTIME: &str = "verification: no loaded plugin holds the ci-verify runtime";
    const PYTHON: &str = "verification: Python 3.11 or later not found";
    assert_eq!(f.doctor_in(None, Some(none)), [approved.as_str(), PYTHON]);
    assert_eq!(f.doctor_in(Some(&session), None), [approved.as_str(), RUNTIME]);
    let scripts = session.root.join("plugins/act-lite/skills/ci-verify/scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(scripts.join("verification.py"), "").unwrap();
    assert_eq!(f.doctor_in(Some(&session), Some(none)), [approved.as_str(), PYTHON]);
    assert_eq!(f.doctor_in(Some(&session), std::env::var_os("PATH").as_deref()), [approved.as_str()]);
}

#[test] // VG§6.4: each line from the file goes through the character rule of the listing
fn special_characters_of_the_policy_are_escaped() {
    let _g = serial();
    let evil = "[meta]\nschema_version = 1\nadr = \"a\\u001b[2J\"\n[[runners]]\nid = \"r\\u202e\"\nfull_cmd = \"x\\ny\" # \t\u{202e}\u{e9}\n";
    let f = only_policy();
    f.ok(&["--verification", "--yes"], "");
    f.push(&[(POLICY, evil.as_bytes())]);
    let (_, err) = f.ok(&["--verification"], "n\n");
    assert!(err.chars().all(|c| c == '\n' || (' '..='~').contains(&c)), "{err:?}");
    assert!(err.contains("decision record: a\\u{1b}[2J\n") && err.contains(LAST), "{err}");
}
