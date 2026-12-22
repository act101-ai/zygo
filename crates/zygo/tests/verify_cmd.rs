//! `zygo verify` (verification gate design VG§7, acceptance items 7, 8, 10, 11 and 14). The runtime is a small Python
//! program that each test writes into a plugin folder of a session; it takes its behaviour from `control.json`. No
//! network, no act101, no act-lite binary. A test needs `git` and Python 3.11 or later.
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use zygo_config::repo_def::approve_policy_in;
use zygo_core::session_dir::SessionDir;
use zygo_work::verification::{read, Outcome, Selection};

const STAND_IN: &str = r#"
import hashlib, json, os, subprocess, sys, time
import sibling

here = os.path.dirname(os.path.abspath(__file__))
args = sys.argv[1:]
assert args[0] == "verify", args
opts = dict(zip(args[1::2], args[2::2]))
with open(os.path.join(here, "control.json")) as f:
    ctl = json.load(f)
with open(os.path.join(here, "argv.json"), "w") as f:
    json.dump({"argv": args, "data": os.environ.get("CLAUDE_PLUGIN_DATA"), "isolated": sys.flags.isolated, "path": sys.path}, f)

def git(*a):
    return subprocess.check_output(["git", "-C", opts["--repo"], *a])

policy = git("show", opts["--policy-ref"] + ":.zygo/verification.toml")
tree = git("rev-parse", opts["--candidate"] + "^{tree}").decode().strip()
logs = []
for name, text in ctl.get("files", {}).items():
    with open(os.path.join(opts["--log-dir"], name), "w") as f:
        f.write(text)
for name, target in ctl.get("symlinks", {}).items():
    os.symlink(target, os.path.join(opts["--log-dir"], name))
for name in ctl.get("logs", []):
    logs.append({"runner": "unit", "file": name})
if ctl.get("child"):
    child = subprocess.Popen(["sleep", "30"])
    with open(os.path.join(here, "child"), "w") as f:
        f.write(str(child.pid))
if ctl.get("wait"):
    open(os.path.join(here, "started"), "w").close()
    for _ in range(400):
        if os.path.exists(os.path.join(here, "go")):
            break
        time.sleep(0.02)
if ctl.get("commit_during"):
    git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false",
        "commit", "-q", "--allow-empty", "-m", "during")
if ctl.get("sleep"):
    open(os.path.join(here, "started"), "w").close()
    time.sleep(ctl["sleep"])
if ctl.get("stderr"):
    sys.stderr.write(ctl["stderr"])
out = {"schema": 1, "policy_digest": hashlib.sha256(policy).hexdigest(), "tree": tree, "result": "passed",
       "selection": "mapped", "reason": "mapped by act-lite", "failed": [], "logs": logs}
out.update(ctl.get("out", {}))
sys.stdout.write(ctl["raw"] if "raw" in ctl else json.dumps(out))
sys.exit(ctl.get("exit", 0))
"#;

const POLICY: &str = "[meta]\nschema = 1\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TEMPLATE_DIR", "")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-C"])
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("git on PATH");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().trim().to_string()
}

struct Fx {
    t: tempfile::TempDir,
    repo: PathBuf,
    home: PathBuf,
    sd: SessionDir,
}

impl Fx {
    /// A repository with one commit on `main` and one more on the branch `work`, which is checked out; with `policy`,
    /// the commit of `main` holds the policy.
    fn new(policy: bool) -> Fx {
        let t = tempfile::tempdir().unwrap();
        let (repo, home) = (t.path().join("repo"), t.path().join("home"));
        let sd = SessionDir::new(t.path().join("session"));
        for d in [&repo, &home, &sd.root] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(home.join("config.toml"), common::NO_MARKETPLACE).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("README"), "seed\n").unwrap();
        std::fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
        if policy {
            std::fs::create_dir_all(repo.join(".zygo")).unwrap();
            std::fs::write(repo.join(".zygo/verification.toml"), POLICY).unwrap();
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "c"]);
        git(&repo, &["checkout", "-q", "-b", "work"]);
        std::fs::write(repo.join("work.txt"), "work\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "w"]);
        Fx { t, repo, home, sd }
    }

    /// A fixture with an approved policy and the stand-in runtime.
    fn ready(control: Value) -> Fx {
        let f = Fx::new(true);
        f.approve();
        f.runtime(control);
        f
    }

    fn approve(&self) {
        let ws = zygo_workspace::identity::workspace_id(&self.repo.join(".git").canonicalize().unwrap());
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(POLICY.as_bytes()));
        approve_policy_in(&common::home_paths(&self.home).approvals_file, &ws, &digest, &self.head()).unwrap();
    }

    fn scripts(&self) -> PathBuf {
        self.sd.root.join("plugins/act-lite/skills/ci-verify/scripts")
    }

    fn runtime(&self, control: Value) {
        let dir = self.scripts();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("verification.py"), STAND_IN).unwrap();
        std::fs::write(dir.join("sibling.py"), "").unwrap();
        self.control(control);
    }

    fn control(&self, control: Value) {
        std::fs::write(self.scripts().join("control.json"), control.to_string()).unwrap();
    }

    fn head(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD"])
    }

    /// Starts a run and returns when its runtime has started and waits (`"wait": true`).
    fn start(&self) -> Child {
        let _ = std::fs::remove_file(self.scripts().join("started"));
        let _ = std::fs::remove_file(self.scripts().join("go"));
        let child = self.command().stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        until("the runtime did not start", || self.scripts().join("started").exists());
        child
    }

    fn go(&self, child: Child) -> Output {
        std::fs::write(self.scripts().join("go"), "").unwrap();
        child.wait_with_output().unwrap()
    }

    /// The `run-*` folders of the session.
    fn run_folders(&self) -> usize {
        let dir = std::fs::read_dir(self.sd.root.join("verify")).into_iter().flatten().flatten();
        dir.filter(|e| e.file_name().to_string_lossy().starts_with("run-")).count()
    }

    fn tree(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD^{tree}"])
    }

    fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_zygo"));
        common::scratch_home(&mut c, &self.home);
        c.arg("verify")
            .current_dir(&self.repo)
            .env("ZYGO_SESSION_DIR", &self.sd.root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // The checkout must never be on the import path, whatever the caller's variables say.
            .env("PYTHONPATH", &self.repo)
            .env("CLAUDE_PLUGIN_DATA", self.t.path().join("other-plugin"))
            .env_remove("ZYGO_SESSION")
            .stdin(Stdio::null());
        // A test runner in the background ignores SIGINT, and an ignored signal stays ignored.
        // SAFETY: `signal` is async-signal-safe, and it takes plain integers.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                for sig in [libc::SIGINT, libc::SIGHUP, libc::SIGTERM] {
                    libc::signal(sig, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        c
    }

    fn verify(&self) -> Output {
        self.command().output().expect("run zygo")
    }

    fn record(&self) -> Option<zygo_work::verification::Record> {
        read(&self.sd, &self.tree()).unwrap()
    }

    fn result_texts(&self) -> String {
        std::fs::read_dir(self.sd.results())
            .map(|d| d.map(|e| String::from_utf8_lossy(&std::fs::read(e.unwrap().path()).unwrap()).into_owned()).collect())
            .unwrap_or_default()
    }

    /// Every file under the session folder, outside the runtime's own folder.
    fn session_texts(&self) -> String {
        fn walk(dir: &Path, out: &mut String) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                match e.file_type() {
                    Ok(t) if t.is_dir() && e.file_name() != "plugins" => walk(&e.path(), out),
                    Ok(t) if t.is_file() => out.push_str(&String::from_utf8_lossy(&std::fs::read(e.path()).unwrap())),
                    _ => {}
                }
            }
        }
        let mut out = String::new();
        walk(&self.sd.root, &mut out);
        out
    }
}

#[track_caller]
fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn reply(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}{}", text(&o.stdout), text(&o.stderr)))
}

/// The exit code 3 with `needle` on stderr.
#[track_caller]
fn not_verified(o: &Output, needle: &str) {
    assert_eq!(o.status.code(), Some(3), "{}{}", text(&o.stdout), text(&o.stderr));
    assert!(text(&o.stderr).contains(needle), "{}", text(&o.stderr));
}

#[test]
fn a_pass_is_recorded_and_printed() {
    let f = Fx::ready(json!({"files": {"unit.log": "all good\n"}, "logs": ["unit.log"]}));
    std::fs::write(f.repo.join("ignored"), "x").unwrap();
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = reply(&o);
    assert_eq!((&out["result"], &out["selection"]), (&json!("passed"), &json!("mapped")));
    assert_eq!(out["failed"], json!([]));
    assert!(!text(&o.stdout).contains("all good"), "no raw log");
    let r = f.record().unwrap();
    assert_eq!((r.result, r.selection), (Outcome::Passed, Some(Selection::Mapped)));
    assert_eq!((r.commit.as_str(), r.base.as_str()), (f.head().as_str(), git(&f.repo, &["rev-parse", "main"]).as_str()));
    assert_eq!(out["logs"], json!(r.logs));
    assert_eq!(r.logs.len(), 1);
    assert!(f.result_texts().contains("all good"));
    let argv: Value = serde_json::from_slice(&std::fs::read(f.scripts().join("argv.json")).unwrap()).unwrap();
    assert_eq!(argv["isolated"], 1);
    let top = f.repo.canonicalize().unwrap();
    assert!(argv["path"].as_array().unwrap().iter().all(|p| !Path::new(p.as_str().unwrap()).starts_with(&top)), "{argv}");
    let args: Vec<&str> = argv["argv"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
    assert_eq!(args[..3], ["verify", "--repo", top.to_str().unwrap()]);
    // No act-lite is delivered: a path where no file is, so the runtime starts no `act-lite` from `PATH`.
    let server = args.iter().position(|a| *a == "--act-lite").map(|i| Path::new(args[i + 1])).expect("--act-lite");
    assert!(server.starts_with(f.sd.root.canonicalize().unwrap().join("verify")) && !server.exists(), "{args:?}");
    // The approval of the policy is the approval of its full commands (VG§9).
    assert!(args.contains(&"--approve-full"), "{args:?}");
}

#[test]
fn the_delivered_act_lite_is_given() {
    let f = Fx::ready(json!({}));
    let server = f.sd.root.join("plugins/act-lite/bin/act-lite-mcp");
    std::fs::create_dir_all(server.parent().unwrap()).unwrap();
    std::fs::write(&server, "").unwrap();
    assert_eq!(f.verify().status.code(), Some(0));
    let argv = std::fs::read_to_string(f.scripts().join("argv.json")).unwrap();
    assert!(argv.contains("\"--act-lite\"") && argv.contains("act-lite-mcp"), "{argv}");
    // The launcher deletes other versions in its data folder: never in the folder that the caller's variable names.
    let argv: Value = serde_json::from_str(&argv).unwrap();
    assert_eq!(argv["data"], json!(common::home_paths(&f.home).cache_dir.join("act-lite")));
}

/// The git of the runtime obeys the config that hides a submodule; a pass with a hidden path is `unknown` (VG§7.2).
#[test]
fn a_changed_file_that_the_git_config_hides_gives_unknown() {
    let by_config = |f: &Fx| {
        git(&f.repo, &["config", "diff.ignoreSubmodules", "all"]);
    };
    let by_file = |f: &Fx| {
        let modules = "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = all\n";
        std::fs::write(f.repo.join(".gitmodules"), modules).unwrap();
        git(&f.repo, &["add", ".gitmodules"]);
        git(&f.repo, &["commit", "-q", "-m", "modules"]);
    };
    for hide in [&by_config as &dyn Fn(&Fx), &by_file] {
        let f = Fx::ready(json!({}));
        // A submodule that is not checked out: an entry of the tree and an empty folder.
        std::fs::create_dir(f.repo.join("sub")).unwrap();
        git(&f.repo, &["update-index", "--add", "--cacheinfo", &format!("160000,{},sub", f.head())]);
        git(&f.repo, &["commit", "-q", "-m", "sub"]);
        hide(&f);
        let o = f.verify();
        assert_eq!(o.status.code(), Some(3), "{}{}", text(&o.stdout), text(&o.stderr));
        assert_eq!(reply(&o)["result"], "unknown");
        assert_eq!(f.record().unwrap().reason, "the git configuration hides changed files");
    }
}

/// The lookup covers the folders of the other clients (OpenCode, Antigravity).
#[test]
fn the_runtime_of_the_other_clients_is_found() {
    for (skill, server) in [
        ("opencode/skills/act-lite-ci-verify", "opencode/plugin-root/act-lite/bin"),
        ("agy/.agents/plugins/zygo-plugin-zygo-act-lite/skills/act-lite-ci-verify", "agy/.agents/plugins/zygo-plugin-zygo-act-lite/bin"),
    ] {
        let f = Fx::new(true);
        f.approve();
        let (from, to) = (f.scripts(), f.sd.root.join(skill).join("scripts"));
        f.runtime(json!({}));
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(from, &to).unwrap();
        std::fs::create_dir_all(f.sd.root.join(server)).unwrap();
        std::fs::write(f.sd.root.join(server).join("act-lite-mcp"), "").unwrap();
        let o = f.verify();
        assert_eq!(o.status.code(), Some(0), "{skill}: {}", text(&o.stderr));
        assert!(std::fs::read_to_string(to.join("argv.json")).unwrap().contains("act-lite-mcp"), "{skill}");
    }
}

#[test]
fn a_failure_is_recorded_and_removes_the_pass() {
    let f = Fx::ready(json!({}));
    assert_eq!(f.verify().status.code(), Some(0));
    f.control(json!({"exit": 1, "out": {"result": "failed", "selection": "full", "failed": ["t::a"]}}));
    let o = f.verify();
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    assert_eq!(reply(&o)["failed"], json!(["t::a"]));
    assert_eq!(f.record().unwrap().result, Outcome::Failed);
}

/// Acceptance 10: a new commit message keeps the record, a changed file does not.
#[test]
fn an_amend_keeps_the_record_and_a_change_does_not() {
    let f = Fx::ready(json!({}));
    assert_eq!(f.verify().status.code(), Some(0));
    git(&f.repo, &["commit", "-q", "--amend", "-m", "new message"]);
    assert_eq!(f.record().unwrap().result, Outcome::Passed);
    std::fs::write(f.repo.join("README"), "changed\n").unwrap();
    git(&f.repo, &["commit", "-q", "-am", "d"]);
    assert_eq!(f.record(), None);
}

/// Acceptance 7.
#[test]
fn a_dirty_tree_exits_3_with_no_record() {
    let f = Fx::ready(json!({}));
    for (file, bytes) in [("untracked", "x"), ("README", "changed\n")] {
        std::fs::write(f.repo.join(file), bytes).unwrap();
        not_verified(&f.verify(), "commit your changes first");
        assert_eq!(f.record(), None, "{file}");
        let _ = std::fs::remove_file(f.repo.join("untracked"));
    }
    assert!(!f.scripts().join("argv.json").exists(), "the runtime did not start");
}

/// Acceptance 8.
#[test]
fn a_commit_during_the_run_gives_unknown() {
    let f = Fx::ready(json!({"commit_during": true}));
    let tree = f.tree();
    let o = f.verify();
    assert_eq!(o.status.code(), Some(3), "{}", text(&o.stderr));
    assert_eq!(reply(&o)["result"], "unknown");
    assert_eq!(read(&f.sd, &tree).unwrap().unwrap().result, Outcome::Unknown);
}

/// A forged or wrong answer is never a pass.
#[test]
fn a_mismatch_is_unknown() {
    let big = "x".repeat(2 << 20);
    let zeros = "0".repeat(64);
    for control in [
        json!({"out": {"tree": "0".repeat(40)}}),
        json!({"out": {"policy_digest": zeros}}),
        json!({"out": {"schema": 2}}),
        json!({"out": {"result": "failed"}}),
        json!({"out": {"result": "unknown"}}),
        json!({"exit": 1}),
        json!({"raw": "not json"}),
        json!({"raw": "{}"}),
        json!({"raw": big}),
        json!({"out": {"selection": "some"}}),
        json!({"out": {"failed": ["t::a"]}}),
        json!({"files": {"unit.log": "x"}, "out": {"logs": [{"file": "unit.log"}]}}),
    ] {
        let f = Fx::ready(control.clone());
        let o = f.verify();
        let shown = control.to_string().chars().take(100).collect::<String>();
        assert_eq!(o.status.code(), Some(3), "{shown}: {}", text(&o.stderr));
        assert_eq!(reply(&o)["result"], "unknown", "{shown}");
        assert_eq!(f.record().unwrap().result, Outcome::Unknown, "{shown}");
    }
}

#[test]
fn an_early_stop_keeps_the_reason_of_the_runtime() {
    let stopped = |result: &str| json!({"exit": 1, "out": {"policy_digest": null, "tree": null, "result": result, "reason": "invalid policy"}});
    let f = Fx::ready(stopped("unknown"));
    assert_eq!(f.verify().status.code(), Some(3));
    let r = f.record().unwrap();
    assert_eq!((r.result.name(), r.reason.as_str()), ("unknown", "invalid policy"));
    f.control(stopped("failed"));
    assert_eq!(f.verify().status.code(), Some(3));
    assert_eq!(f.record().unwrap().reason, "the runtime result names another policy");
}

#[test]
fn a_killed_run_leaves_no_pass() {
    let f = Fx::ready(json!({}));
    assert_eq!(f.verify().status.code(), Some(0));
    f.control(json!({"wait": true}));
    let mut child = f.start();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(f.record().unwrap().result, Outcome::Unknown);
    // SIGKILL leaves the run folder; the next run removes it.
    assert_eq!(f.run_folders(), 1);
    std::fs::write(f.scripts().join("go"), "").unwrap();
    f.control(json!({}));
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(f.run_folders(), 0);
}

#[test]
fn a_signal_stops_the_runtime_group_and_removes_the_logs() {
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        let f = Fx::ready(json!({"child": true, "wait": true, "files": {"unit.log": "raw"}}));
        let child = f.start();
        let grandchild: i32 = std::fs::read_to_string(f.scripts().join("child")).unwrap().parse().unwrap();
        // SAFETY: `kill` takes plain integers; the child is not reaped yet.
        assert_eq!(unsafe { libc::kill(child.id() as i32, sig) }, 0);
        let o = child.wait_with_output().unwrap();
        not_verified(&o, "stopped by a signal");
        assert_eq!(f.run_folders(), 0, "{sig}");
        // SAFETY: signal 0 only asks whether the process exists.
        until("the process that the runtime started still runs", || unsafe { libc::kill(grandchild, 0) } != 0);
        assert_eq!(f.record().unwrap().result, Outcome::Unknown);
    }
}

#[test]
fn a_second_run_for_the_same_tree_is_refused() {
    let f = Fx::ready(json!({"wait": true}));
    let first = f.start();
    let o = f.verify();
    not_verified(&o, "another zygo verify runs for this commit");
    assert_eq!(f.record().unwrap().result, Outcome::Unknown);
    assert_eq!(f.run_folders(), 1, "the folder of the run that lives is kept");
    let o = f.go(first);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(f.record().unwrap().result, Outcome::Passed);
}

#[test]
fn a_file_edited_during_the_run_gives_unknown() {
    let f = Fx::ready(json!({"wait": true}));
    let child = f.start();
    std::fs::write(f.repo.join("README"), "edited\n").unwrap();
    let o = f.go(child);
    assert_eq!(o.status.code(), Some(3), "{}", text(&o.stderr));
    assert_eq!(reply(&o)["result"], "unknown");
    assert_eq!(f.record().unwrap().reason, "the checkout changed during the run");
}

#[test]
fn a_policy_approved_during_the_run_gives_unknown() {
    let f = Fx::ready(json!({"wait": true}));
    let child = f.start();
    let new = format!("{POLICY}# new\n");
    git(&f.repo, &["checkout", "-q", "-b", "other", "main"]);
    std::fs::write(f.repo.join(".zygo/verification.toml"), &new).unwrap();
    git(&f.repo, &["commit", "-q", "-am", "p"]);
    let commit = f.head();
    git(&f.repo, &["checkout", "-q", "work"]);
    let ws = zygo_workspace::identity::workspace_id(&f.repo.join(".git").canonicalize().unwrap());
    let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(new.as_bytes()));
    approve_policy_in(&common::home_paths(&f.home).approvals_file, &ws, &digest, &commit).unwrap();
    let o = f.go(child);
    assert_eq!(o.status.code(), Some(3), "{}", text(&o.stderr));
    assert_eq!(f.record().unwrap().reason, "the policy in force changed during the run");
}

/// With the commit in the default branch no file is changed, so only a full selection can pass.
#[test]
fn a_commit_of_the_default_branch_passes_with_a_full_selection_only() {
    let f = Fx::ready(json!({}));
    let work = f.head();
    // The default branch at the commit, then one commit ahead of it.
    for ahead in [false, true] {
        git(&f.repo, &["branch", "-f", "main", &work]);
        if ahead {
            git(&f.repo, &["checkout", "-q", "main"]);
            git(&f.repo, &["commit", "-q", "--allow-empty", "-m", "ahead"]);
            git(&f.repo, &["checkout", "-q", "work"]);
        }
        f.control(json!({}));
        let o = f.verify();
        assert_eq!(o.status.code(), Some(3), "{ahead}: {}", text(&o.stderr));
        assert_eq!(reply(&o)["result"], "unknown");
        assert!(reply(&o)["reason"].as_str().unwrap().contains("no file is changed"), "{}", text(&o.stdout));
        f.control(json!({"out": {"selection": "full"}}));
        let o = f.verify();
        assert_eq!(o.status.code(), Some(0), "{ahead}: {}", text(&o.stderr));
        f.control(json!({"exit": 1, "out": {"result": "failed"}}));
        assert_eq!(f.verify().status.code(), Some(1), "a failure stays a failure");
    }
}

#[test]
fn an_ancestry_that_cannot_be_computed_is_not_verified() {
    let f = Fx::ready(json!({}));
    let bin = f.t.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|d| d.join("git")).find(|p| p.is_file()).unwrap();
    let shim = format!("#!/bin/sh\ncase \"$*\" in *merge-base*) exit 128;; esac\nexec '{}' \"$@\"\n", real.display());
    std::fs::write(bin.join("git"), shim).unwrap();
    std::fs::set_permissions(bin.join("git"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let o = f.command().env("PATH", path).output().unwrap();
    not_verified(&o, "cannot compare the commit with the default branch");
    assert_eq!(f.record(), None);
}

impl Fx {
    /// One commit on `main` after the branch point of `work`; `work` stays checked out.
    fn advance_main(&self) -> String {
        git(&self.repo, &["checkout", "-q", "main"]);
        git(&self.repo, &["commit", "-q", "--allow-empty", "-m", "ahead"]);
        let tip = self.head();
        git(&self.repo, &["checkout", "-q", "work"]);
        tip
    }

    fn base_arg(&self) -> String {
        let argv: Value = serde_json::from_slice(&std::fs::read(self.scripts().join("argv.json")).unwrap()).unwrap();
        let args = argv["argv"].as_array().unwrap();
        args[args.iter().position(|a| a == "--base-ref").unwrap() + 1].as_str().unwrap().to_string()
    }
}

/// The runtime needs an ancestor of the commit: a branch behind the default branch gets the merge base.
#[test]
fn the_base_of_a_branch_behind_the_default_branch_is_the_merge_base() {
    let f = Fx::ready(json!({}));
    let fork = git(&f.repo, &["rev-parse", "main"]);
    let tip = f.advance_main();
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}{}", text(&o.stdout), text(&o.stderr));
    assert_ne!(fork, tip);
    assert_eq!(f.base_arg(), fork);
    assert_eq!(f.record().unwrap().base, fork);
}

#[test]
fn no_merge_base_is_not_verified() {
    let f = Fx::ready(json!({}));
    let other = git(&f.repo, &["commit-tree", "-m", "unrelated", "HEAD^{tree}"]);
    git(&f.repo, &["update-ref", "refs/heads/main", &other]);
    let o = f.verify();
    not_verified(&o, "the commit has no merge base with the default branch");
    assert!(!text(&o.stderr).contains("shallow"), "{}", text(&o.stderr));
    assert_eq!(f.record(), None);
}

/// A clone whose history is cut before the branch point has no base to give.
#[test]
fn a_shallow_clone_with_no_merge_base_is_not_verified() {
    let f = Fx::ready(json!({}));
    let tip = f.advance_main();
    std::fs::write(f.repo.join(".git/shallow"), format!("{}\n{tip}\n", f.head())).unwrap();
    assert_eq!(git(&f.repo, &["rev-parse", "--is-shallow-repository"]), "true");
    not_verified(&f.verify(), "this clone is shallow; run git fetch --unshallow");
    assert_eq!(f.record(), None);
}

/// An edit that git is told not to see is still a dirty working tree.
#[test]
fn a_hidden_edit_is_a_dirty_tree() {
    let edit = |f: &Fx| std::fs::write(f.repo.join("README"), "hidden\n").unwrap();
    let cases: [(&str, &dyn Fn(&Fx)); 6] = [
        ("assume-unchanged", &|f| {
            git(&f.repo, &["update-index", "--assume-unchanged", "README"]);
            edit(f);
        }),
        ("skip-worktree", &|f| {
            git(&f.repo, &["update-index", "--skip-worktree", "README"]);
            edit(f);
        }),
        ("core.ignoreStat", &|f| {
            git(&f.repo, &["config", "core.ignoreStat", "true"]);
            // The checkout of a file sets its assume-unchanged bit.
            std::fs::remove_file(f.repo.join("README")).unwrap();
            git(&f.repo, &["checkout", "-q", "--", "README"]);
            edit(f);
        }),
        ("fsmonitor", &|f| {
            let hook = f.t.path().join("fsmonitor.sh");
            std::fs::write(&hook, "#!/bin/sh\nprintf 'token\\0'\n").unwrap();
            std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            git(&f.repo, &["config", "core.fsmonitor", hook.to_str().unwrap()]);
            git(&f.repo, &["update-index", "--fsmonitor"]);
            git(&f.repo, &["status"]);
            git(&f.repo, &["status"]);
            edit(f);
        }),
        ("sparse checkout", &|f| {
            git(&f.repo, &["sparse-checkout", "set", "--no-cone", "/*", "!/work.txt"]);
            assert!(!f.repo.join("work.txt").exists());
        }),
        ("a hidden removal", &|f| {
            git(&f.repo, &["update-index", "--skip-worktree", "README"]);
            std::fs::remove_file(f.repo.join("README")).unwrap();
        }),
    ];
    for (what, hide) in cases {
        let f = Fx::ready(json!({}));
        hide(&f);
        let index = std::fs::read(f.repo.join(".git/index")).unwrap();
        let o = f.verify();
        assert_eq!(o.status.code(), Some(3), "{what}: {}{}", text(&o.stdout), text(&o.stderr));
        assert!(text(&o.stderr).contains("commit your changes first"), "{what}: {}", text(&o.stderr));
        assert_eq!(std::fs::read(f.repo.join(".git/index")).unwrap(), index, "{what}: the index of the user is not written");
        assert_eq!(f.record(), None, "{what}");
    }
}

#[test]
fn a_clean_tree_with_filters_and_a_submodule_is_clean() {
    let f = Fx::ready(json!({}));
    let lib = f.t.path().join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    git(&lib, &["init", "-q", "-b", "main"]);
    std::fs::write(lib.join("a"), "a\n").unwrap();
    git(&lib, &["add", "-A"]);
    git(&lib, &["commit", "-q", "-m", "a"]);
    git(&f.repo, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", lib.to_str().unwrap(), "sub"]);
    git(&f.repo, &["config", "filter.up.clean", "tr a-z A-Z"]);
    git(&f.repo, &["config", "filter.up.smudge", "tr A-Z a-z"]);
    std::fs::write(f.repo.join(".gitattributes"), "*.up filter=up\n*.crlf text eol=crlf\n").unwrap();
    std::fs::write(f.repo.join("x.up"), "lower\n").unwrap();
    std::fs::write(f.repo.join("x.crlf"), "one\r\ntwo\r\n").unwrap();
    git(&f.repo, &["add", "-A"]);
    git(&f.repo, &["commit", "-q", "-m", "filters"]);
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}{}", text(&o.stdout), text(&o.stderr));
    // A hidden edit in the submodule.
    git(&f.repo.join("sub"), &["update-index", "--assume-unchanged", "a"]);
    std::fs::write(f.repo.join("sub/a"), "hidden\n").unwrap();
    not_verified(&f.verify(), "commit your changes first");
}

#[test]
fn a_missing_runtime_is_not_verified() {
    let f = Fx::new(true);
    f.approve();
    // A runtime in the repository is never used.
    std::fs::create_dir_all(f.repo.join(".git/info")).unwrap();
    std::fs::write(f.repo.join(".git/info/exclude"), "skills\n").unwrap();
    std::fs::create_dir_all(f.repo.join("skills/ci-verify/scripts")).unwrap();
    std::fs::write(f.repo.join("skills/ci-verify/scripts/verification.py"), STAND_IN).unwrap();
    not_verified(&f.verify(), "no loaded plugin holds the ci-verify runtime");
    assert_eq!(f.record(), None);
}

#[test]
fn a_missing_python_is_not_verified() {
    let f = Fx::ready(json!({}));
    // A `PATH` with `git` only, and an old `python3`.
    let bin = f.t.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|d| d.join("git")).find(|p| p.is_file()).unwrap();
    std::os::unix::fs::symlink(real, bin.join("git")).unwrap();
    std::os::unix::fs::symlink("/bin/false", bin.join("python3")).unwrap();
    let o = f.command().env("PATH", &bin).output().unwrap();
    not_verified(&o, "Python 3.11 or later not found");
    assert_eq!(f.record(), None);
}

#[test]
fn only_a_file_in_the_log_folder_is_stored() {
    let f = Fx::ready(json!({}));
    let outside = f.t.path().join("outside.log");
    std::fs::write(&outside, "outside-content\n").unwrap();
    f.control(json!({
        "files": {"ok.log": "ok-content\n"},
        "symlinks": {"link.log": outside},
        "logs": ["../../outside.log", outside, "link.log", "..", "none.log", "ok.log"],
    }));
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(reply(&o)["logs"].as_array().unwrap().len(), 1);
    assert!(reply(&o)["reason"].as_str().unwrap().contains("5 logs not stored"), "{}", text(&o.stdout));
    let stored = f.result_texts();
    assert!(stored.contains("ok-content") && !stored.contains("outside-content"), "{stored}");
}

/// Acceptance 11. The secret is built here, so this file holds no credential-shaped string.
#[test]
fn a_secret_is_redacted_everywhere() {
    let secret = format!("ghp_{}", "a1B2".repeat(9));
    let line = format!("token={secret}\n");
    let f = Fx::ready(json!({
        "files": {"unit.log": line}, "logs": ["unit.log"], "exit": 1, "stderr": line,
        "out": {"result": "failed", "reason": line, "failed": [line]},
    }));
    let o = f.verify();
    assert_eq!(o.status.code(), Some(1), "{}", text(&o.stderr));
    for (what, s) in [("stdout", text(&o.stdout)), ("stderr", text(&o.stderr)), ("session", f.session_texts())] {
        assert!(!s.contains(&secret), "{what}: {s}");
    }
    assert!(f.result_texts().contains("[REDACTED:"));
}

#[test]
fn no_redaction_stores_no_log_and_no_outside_text() {
    let f = Fx::ready(json!({"files": {"unit.log": "raw-log\n"}, "logs": ["unit.log"], "out": {"reason": "outside-reason"}}));
    std::fs::write(f.sd.root.join("team.toml"), "[features.redaction]\nsecrets = \"not-a-bool\"\n").unwrap();
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    let out = reply(&o);
    assert_eq!((&out["logs"], &out["failed"]), (&json!([]), &json!([])));
    assert!(out["reason"].as_str().unwrap().contains("redaction did not run"), "{out}");
    assert!(!f.session_texts().contains("raw-log") && !text(&o.stdout).contains("outside-reason"));
}

#[test]
fn long_and_many_names_are_cut() {
    let names: Vec<String> = (0..80).map(|i| format!("{i}-{}", "n".repeat(500))).collect();
    let f = Fx::ready(json!({"exit": 1, "out": {"result": "failed", "reason": "r".repeat(5000), "failed": names}}));
    let out = reply(&f.verify());
    assert_eq!(out["failed"].as_array().unwrap().len(), 50);
    assert!(out["failed"][0].as_str().unwrap().len() <= 200);
    assert!(out["reason"].as_str().unwrap().len() <= 1000);
}

/// Acceptance 14.
#[test]
fn no_policy_is_no_verification() {
    let f = Fx::new(false);
    let o = f.verify();
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "no verification policy\n");
    assert_eq!(f.record(), None);
    assert!(!f.sd.root.join("verify").exists());
}

#[test]
fn a_policy_that_is_not_usable_names_the_approval() {
    let approve = "zygo workspace approve --verification";
    let f = Fx::new(true);
    f.runtime(json!({}));
    not_verified(&f.verify(), approve);
    // An approved commit that is gone.
    let ws = zygo_workspace::identity::workspace_id(&f.repo.join(".git").canonicalize().unwrap());
    approve_policy_in(&common::home_paths(&f.home).approvals_file, &ws, &"a".repeat(64), &"b".repeat(40)).unwrap();
    not_verified(&f.verify(), approve);
    std::fs::write(common::home_paths(&f.home).approvals_file, "[[verification").unwrap();
    not_verified(&f.verify(), approve);
    assert_eq!(f.record(), None);
}

#[test]
fn wrong_use_exits_2() {
    let f = Fx::ready(json!({}));
    let o = f.command().env_remove("ZYGO_SESSION_DIR").output().unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
    let o = f.command().arg("extra").output().unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", text(&o.stderr));
}

/// Acceptance 13 with the real runtime. `ZYGO_TEST_CI_VERIFY` is the folder of a plugin that holds the skill
/// `ci-verify`; `ZYGO_TEST_ACT_LITE`, when set, is the act-lite launcher `bin/act-lite-mcp`.
mod real {
    use super::*;

    const ADR: &str = "# Context\n# Decision\n# Tier justification\n# Runner\n# Fallback\n# Deferred decisions\n# Retirement record\n";
    const ADD: &str = "def add(a, b):\n    return a + b\n";
    const PYTHON: &str = r#"targeted = ["python3", "-m", "unittest", "{target}"]
full = ["python3", "-m", "unittest"]
count_format = "python""#;

    /// The policy with one runner whose commands and count are `commands`.
    fn policy(commands: &str) -> String {
        let tier = |name: &str| {
            format!("[tiers.{name}]\nexecution = \"manual\"\nchecks = [\"test\"]\nkind = \"test\"\nrunners = [\"python\"]\ntrigger = \"manual\"\nprovider = \"optional\"\nadr = \"#runner\"\n")
        };
        format!(
            r##"equivalence_groups = []
[meta]
schema = 1
adr = "docs/adr/0001.md"
provider = "act-lite"
downgrade = "degrade"
mode = "shadow"
[receipt]
mode = "best-effort"
bind = ["base", "tree", "topology"]
cache = ".zygo/cache/last-receipt.json"
[reconciliation]
strategy = "manual"
max_attempts = 3
[[runners]]
id = "python"
roots = ["src", "tests"]
{commands}
target_format = "file"
test_mapping = {{ "src" = ["tests/test_calc.py"], "tests" = ["tests/test_calc.py"] }}
adr = "#runner"
{}{}{}cadence = "weekly"
[fallbacks]
full_local = "#fallback"
integration = "#fallback"
[[targets]]
id = "linux"
configuration = "default"
"##,
            tier("local"),
            tier("integration"),
            tier("async")
        )
    }

    fn write(f: &Fx, path: &str, text: &str) {
        let file = f.repo.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn commit(f: &Fx) {
        git(&f.repo, &["add", "-A"]);
        git(&f.repo, &["commit", "-q", "-m", "c"]);
    }

    /// Commits the policy on the checked-out branch and approves it.
    fn approve(f: &Fx, text: &str) {
        write(f, ".zygo/verification.toml", text);
        commit(f);
        let ws = zygo_workspace::identity::workspace_id(&f.repo.join(".git").canonicalize().unwrap());
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(text.as_bytes()));
        approve_policy_in(&common::home_paths(&f.home).approvals_file, &ws, &digest, &f.head()).unwrap();
    }

    /// A Python project on `main` with an approved policy, the real runtime in the session and `work` checked out.
    fn project(commands: &str) -> Fx {
        let plugin = PathBuf::from(std::env::var_os("ZYGO_TEST_CI_VERIFY").expect("set ZYGO_TEST_CI_VERIFY to the plugin folder"));
        let t = tempfile::tempdir().unwrap();
        let (repo, home) = (t.path().join("repo"), t.path().join("home"));
        let sd = SessionDir::new(t.path().join("session"));
        for d in [&repo, &home, &sd.root] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(home.join("config.toml"), common::NO_MARKETPLACE).unwrap();
        let f = Fx { t, repo, home, sd };
        git(&f.repo, &["init", "-q", "-b", "main"]);
        write(&f, ".gitignore", "__pycache__/\n");
        write(&f, "src/__init__.py", "");
        write(&f, "src/calc.py", ADD);
        write(&f, "tests/__init__.py", "");
        write(
            &f,
            "tests/test_calc.py",
            "import unittest\n\nfrom src.calc import add\n\n\nclass Add(unittest.TestCase):\n    def test_add(self):\n        self.assertEqual(add(1, 2), 3)\n",
        );
        write(&f, "docs/adr/0001.md", ADR);
        approve(&f, &policy(commands));
        git(&f.repo, &["checkout", "-q", "-b", "work"]);
        std::fs::create_dir_all(f.scripts()).unwrap();
        std::fs::copy(plugin.join("skills/ci-verify/scripts/verification.py"), f.scripts().join("verification.py")).expect("the runtime");
        f
    }

    fn server(f: &Fx) -> PathBuf {
        f.sd.root.join("plugins/act-lite/bin/act-lite-mcp")
    }

    fn set_server(f: &Fx, run: &str) {
        std::fs::create_dir_all(server(f).parent().unwrap()).unwrap();
        script(&server(f), run);
    }

    fn script(file: &Path, run: &str) {
        std::fs::write(file, format!("#!/bin/sh\n{run}\n")).unwrap();
        std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    /// One run: the reply, after the record is compared with it. A runtime log that zygo did not store is noted in
    /// `lost`.
    fn run(f: &Fx, what: &str, lost: &mut Vec<String>) -> Value {
        let mut c = f.command();
        c.env_remove("PYTHONPATH");
        // Two versions of `calc.py` have one size, and a checkout can write them in one second: Python then takes the
        // cached bytecode of the other version.
        c.env("PYTHONDONTWRITEBYTECODE", "1");
        // The delivered launcher may take `act-lite` from `PATH`; this test has it from the launcher only. With no
        // delivered server an `act-lite` on `PATH` must not start: this one leaves a file.
        let (bin, started) = (f.t.path().join("path-bin"), f.t.path().join("act-lite-started"));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|d| !d.join("act-lite").exists()).collect();
        if !server(f).exists() {
            std::fs::create_dir_all(&bin).unwrap();
            script(&bin.join("act-lite"), &format!("touch '{}'\nexit 1", started.display()));
            dirs.insert(0, bin);
        }
        c.env("PATH", std::env::join_paths(dirs).unwrap());
        let start = Instant::now();
        let o = c.output().expect("run zygo");
        let out = reply(&o);
        eprintln!("{what}: exit {:?}, {:?}, {out}", o.status.code(), start.elapsed());
        assert!(!started.exists(), "{what}: the act-lite of PATH started");
        let r = f.record().unwrap();
        assert_eq!(json!({"result": r.result, "selection": r.selection, "reason": r.reason, "failed": r.failed, "logs": r.logs}), out, "{what}");
        assert_eq!(r.commit, f.head(), "{what}");
        assert_eq!(r.base, git(&f.repo, &["merge-base", "main", "HEAD"]), "{what}");
        let code = match r.result {
            Outcome::Passed => 0,
            Outcome::Failed => 1,
            Outcome::Unknown => 3,
        };
        assert_eq!(o.status.code(), Some(code), "{what}");
        if r.logs.is_empty() || r.reason.contains("not stored") {
            lost.push(format!("{what}: {}", r.reason));
        }
        out
    }

    fn outcome(reply: &Value) -> (&str, &str) {
        (reply["result"].as_str().unwrap(), reply["selection"].as_str().unwrap_or("none"))
    }

    #[test]
    #[ignore = "needs the real ci-verify runtime: set ZYGO_TEST_CI_VERIFY (and ZYGO_TEST_ACT_LITE)"]
    fn zygo_verify_with_the_real_runtime() {
        let f = project(PYTHON);
        let lost = &mut Vec::new();
        let launcher = std::env::var("ZYGO_TEST_ACT_LITE").ok();
        if let Some(launcher) = &launcher {
            set_server(&f, &format!("exec '{launcher}' \"$@\""));
        }
        let changed = format!("{ADD}\n\ndef double(a):\n    return add(a, a)\n");
        write(&f, "src/calc.py", &changed);
        commit(&f);
        let out = run(&f, "a real change", lost);
        assert_eq!(outcome(&out), ("passed", if launcher.is_some() { "mapped" } else { "full" }));

        write(&f, "src/calc.py", "def add(a, b):\n    return a - b\n");
        commit(&f);
        let out = run(&f, "a failing test", lost);
        assert_eq!((outcome(&out).0, &out["failed"]), ("failed", &json!(["python"])));

        write(&f, "src/calc.py", &changed);
        commit(&f);
        git(&f.repo, &["checkout", "-q", "main"]);
        assert_eq!(outcome(&run(&f, "a commit of the default branch", lost)), ("passed", "full"));

        write(&f, "README", "ahead\n");
        commit(&f);
        git(&f.repo, &["checkout", "-q", "work"]);
        assert_eq!(outcome(&run(&f, "a branch behind the default branch", lost)).0, "passed");

        set_server(&f, "exit 1");
        assert_eq!(outcome(&run(&f, "an act-lite that fails", lost)), ("passed", "full"));
        std::fs::remove_file(server(&f)).unwrap();
        assert_eq!(outcome(&run(&f, "no act-lite", lost)), ("passed", "full"));
        assert!(lost.is_empty(), "runtime logs that zygo did not store: {lost:#?}");
    }

    #[test]
    #[ignore = "needs the real ci-verify runtime: set ZYGO_TEST_CI_VERIFY"]
    fn an_exit_code_count_passes_with_nonempty_tests_only() {
        let quiet = "targeted = [\"python3\", \"-c\", \"print('done')\", \"{target}\"]\nfull = [\"python3\", \"-c\", \"print('done')\"]\ncount_format = \"exit-code\"";
        let f = project(&format!("{quiet}\nnonempty_tests = true"));
        let lost = &mut Vec::new();
        write(&f, "src/calc.py", &format!("{ADD}# one\n"));
        commit(&f);
        assert_eq!(outcome(&run(&f, "exit-code with nonempty_tests", lost)).0, "passed");

        git(&f.repo, &["checkout", "-q", "main"]);
        approve(&f, &policy(quiet));
        git(&f.repo, &["checkout", "-q", "work"]);
        assert_eq!(outcome(&run(&f, "exit-code without nonempty_tests", lost)).0, "unknown");
        assert!(lost.is_empty(), "runtime logs that zygo did not store: {lost:#?}");
    }
}
