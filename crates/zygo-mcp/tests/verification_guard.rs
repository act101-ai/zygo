//! The guard `verification` of `work_verdict` (verification gate design VG§8, acceptance items 9, 10, 12 and 14). A
//! real git repository, the approvals file and the record of a scratch session; no runtime runs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use zygo_config::repo_def::approve_policy_in;
use zygo_config::Level;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_mcp::tool::{Tool, ToolError};
use zygo_mcp::tools::work::{verdict_tool, verification_gate};
use zygo_usage::{Filter, Store, WorkUnitRow};
use zygo_work::verification::{write, Outcome, Record};

const UNIT: &str = "beads:bd-1";
const POLICY: &str = "[meta]\nschema_version = 1\n";
/// `dispositions` is off, so only the guard under test reports.
const OFF: &str = "[guards]\ndispositions = \"monitor\"\n";

fn digest() -> String {
    zygo_usage::sha256_hex(POLICY.as_bytes())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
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
    sd: SessionDir,
    paths: Paths,
}

impl Fx {
    /// A repository on `main`; `files` are in its one commit. The user config is `config`.
    fn new(files: &[(&str, &str)], config: &str) -> Fx {
        let t = tempfile::tempdir().unwrap();
        let repo = t.path().join("repo");
        std::fs::create_dir_all(repo.join(".zygo")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        for (name, text) in [("README", "seed\n")].iter().chain(files) {
            std::fs::write(repo.join(name), text).unwrap();
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "c"]);
        let repo = repo.canonicalize().unwrap();
        let home = t.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths {
            config_file: home.join("config.toml"),
            sessions_dir: home.join("sessions"),
            marketplaces_dir: home.join("marketplaces"),
            plugin_store: home.join("plugins"),
            approvals_file: home.join("approvals.toml"),
            usage_db: home.join("usage.db"),
            cache_dir: home.join("cache"),
            data_dir: home.clone(),
        };
        std::fs::write(&paths.config_file, config).unwrap();
        let sd = SessionDir::new(t.path().join("session"));
        sd.create().unwrap();
        SessionView { session: "S1".into(), repo_root: Some(repo.to_str().unwrap().into()), ..Default::default() }.save(&sd).unwrap();
        let store = Store::open(&paths.usage_db).unwrap();
        for round in 1..=3 {
            store
                .insert_work_unit(&WorkUnitRow {
                    unit: UNIT.into(),
                    round,
                    session: zygo_work::hooks::session_id(&sd),
                    agent_id: "a1".into(),
                    began_at: 100,
                    ..Default::default()
                })
                .unwrap();
        }
        Fx { t, repo, sd, paths }
    }

    fn with_policy(config: &str) -> Fx {
        Fx::new(&[(".zygo/verification.toml", POLICY)], config)
    }

    fn approve(&self, digest: &str, commit: &str) {
        let ws = zygo_workspace::identity::workspace_id(&self.repo.join(".git"));
        approve_policy_in(&self.paths.approvals_file, &ws, digest, commit).unwrap();
    }

    fn approved(config: &str) -> Fx {
        let f = Fx::with_policy(config);
        f.approve(&digest(), &f.head());
        f
    }

    fn head(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD"])
    }

    fn record(&self, result: Outcome, policy: &str) {
        let commit = self.head();
        let tree = git(&self.repo, &["rev-parse", "HEAD^{tree}"]);
        let r = Record {
            result,
            tree,
            commit: commit.clone(),
            policy: policy.into(),
            base: commit,
            selection: None,
            reason: String::new(),
            failed: vec![],
            logs: vec![],
            started_at: 1,
            ended_at: 2,
        };
        write(&self.sd, &r).unwrap();
    }

    /// Removes the object of the policy: the default branch cannot be read.
    fn lose_the_policy_blob(&self) {
        let oid = git(&self.repo, &["rev-parse", "HEAD:.zygo/verification.toml"]);
        std::fs::remove_file(self.repo.join(".git/objects").join(&oid[..2]).join(&oid[2..])).unwrap();
    }

    fn keep(&self, round: u32, head: Option<&str>) -> Result<String, String> {
        let mut args = json!({"unit": UNIT, "round": round, "verdict": "keep", "dispositions": []});
        if let Some(h) = head {
            args["head"] = json!(h);
        }
        match verdict_tool(self.paths.clone(), &self.sd).call(args) {
            Ok(Value::String(s)) => Ok(s),
            Err(ToolError::Failed(s)) => Err(s),
            other => panic!("{other:?}"),
        }
    }

    fn keep_head(&self) -> Result<String, String> {
        self.keep(1, Some(&self.head()))
    }

    fn verdict(&self, round: u32) -> Option<String> {
        let rows = Store::open(&self.paths.usage_db).unwrap().work_units(&Filter::default()).unwrap();
        rows.into_iter().find(|r| r.round == round).unwrap().verdict
    }

    fn short(&self) -> String {
        self.head()[..12].to_string()
    }

    fn level(&self) -> Level {
        verification_gate(&self.paths, &self.sd, Some(&self.repo), None).0
    }
}

const RECORDED: &str = "recorded keep for beads:bd-1 round 1";

fn told(problem: &str) -> Result<String, String> {
    Ok(format!("{RECORDED}\nzygo: verification: {problem}"))
}

/// Acceptance 14: no policy and no approval, at each level.
#[test]
fn no_policy_no_text() {
    let f = Fx::new(&[], OFF);
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
    let f = Fx::new(&[], "[guards]\ndispositions = \"monitor\"\nverification = \"enforce\"\n");
    assert_eq!(f.keep(1, None), Ok(RECORDED.into()));
    // A default-branch policy that cannot be read is no text at `notify`: the repository may have none.
    let f = Fx::new(&[(".zygo/verification.toml", POLICY)], OFF);
    f.lose_the_policy_blob();
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
}

#[test]
fn an_unread_policy_is_refused_at_enforce() {
    let f = Fx::new(&[(".zygo/verification.toml", POLICY)], "[guards]\ndispositions = \"monitor\"\nverification = \"enforce\"\n");
    f.lose_the_policy_blob();
    assert_eq!(f.keep_head(), Err("zygo: keep refused: the verification policy cannot be read".into()));
}

/// An invalid default-branch policy is a policy that waits for approval.
#[test]
fn an_invalid_policy_is_not_approved() {
    let f = Fx::new(&[(".zygo/verification.toml", "not toml [")], OFF);
    assert_eq!(f.keep_head(), told("the verification policy is not approved"));
    let f = Fx::new(&[(".zygo/verification.toml", "not toml [")], "[guards]\ndispositions = \"monitor\"\nverification = \"enforce\"\n");
    assert_eq!(f.keep_head(), Err("zygo: keep refused: the verification policy is not approved".into()));
}

#[test]
fn no_repository_root_is_no_problem() {
    let f = Fx::new(&[], OFF);
    assert_eq!(verification_gate(&f.paths, &f.sd, None, None).1, None);
    // A root that is not a checkout stays a problem.
    let problem = verification_gate(&f.paths, &f.sd, Some(f.t.path()), None).1;
    assert_eq!(problem.as_deref(), Some("cannot check: no git checkout"));
}

/// Each row of VG§8.1, at the default level.
#[test]
fn each_row_of_the_table() {
    let f = Fx::with_policy(OFF);
    assert_eq!(f.keep_head(), told("the verification policy is not approved"));

    f.approve(&digest(), &"b".repeat(40));
    assert_eq!(f.keep_head(), told("the approved verification policy cannot be read"));
    std::fs::write(&f.paths.approvals_file, "[[verification").unwrap();
    assert_eq!(f.keep_head(), told("the approved verification policy cannot be read"));

    let f = Fx::approved(OFF);
    let c = f.short();
    assert_eq!(f.keep_head(), told(&format!("commit {c} is not verified; run zygo verify")));
    f.record(Outcome::Passed, &"0".repeat(64));
    assert_eq!(f.keep_head(), told(&format!("commit {c} was verified with an older policy; run zygo verify")));
    for (result, word) in [(Outcome::Failed, "failed"), (Outcome::Unknown, "unknown")] {
        f.record(result, &digest());
        assert_eq!(f.keep_head(), told(&format!("verification of commit {c}: {word}")));
    }
    f.record(Outcome::Passed, &digest());
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
    let tree = git(&f.repo, &["rev-parse", "HEAD^{tree}"]);
    std::fs::write(zygo_work::verification::record_path(&f.sd, &tree), "{").unwrap();
    assert_eq!(f.keep_head(), told(&format!("verification of commit {c}: unknown")));
}

#[test]
fn the_head_must_name_a_commit() {
    let f = Fx::approved(OFF);
    assert_eq!(f.keep(1, None), told("no head commit"));
    assert_eq!(f.keep(1, Some(&"a".repeat(40))), told("no head commit"));
}

/// Acceptance 9 and 10.
#[test]
fn a_later_failure_and_a_changed_file_are_reported() {
    let f = Fx::approved(OFF);
    f.record(Outcome::Passed, &digest());
    git(&f.repo, &["commit", "-q", "--amend", "-m", "new message"]);
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
    f.record(Outcome::Failed, &digest());
    assert_eq!(f.keep_head(), told(&format!("verification of commit {}: failed", f.short())));
    f.record(Outcome::Passed, &digest());
    std::fs::write(f.repo.join("README"), "changed\n").unwrap();
    git(&f.repo, &["commit", "-q", "-am", "d"]);
    assert_eq!(f.keep_head(), told(&format!("commit {} is not verified; run zygo verify", f.short())));
}

/// Acceptance 12: the three levels.
#[test]
fn the_levels() {
    let f = Fx::approved("[guards]\ndispositions = \"monitor\"\nverification = \"monitor\"\n");
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
    assert_eq!(f.verdict(1).as_deref(), Some("keep"));

    let f = Fx::approved("[guards]\ndispositions = \"monitor\"\nverification = \"enforce\"\n");
    let problem = format!("commit {} is not verified; run zygo verify", f.short());
    assert_eq!(f.keep_head(), Err(format!("zygo: keep refused: {problem}")));
    assert_eq!(f.verdict(1), None, "not recorded");
    f.record(Outcome::Passed, &digest());
    assert_eq!(f.keep_head(), Ok(RECORDED.into()));
}

#[test]
fn both_guards_report_in_one_reply() {
    let f = Fx::approved("[guards]\ndispositions = \"notify\"\n");
    let out = f.keep(1, None).unwrap();
    assert!(out.starts_with(&format!("{RECORDED}\nzygo: dispositions: no head commit")), "{out}");
    assert!(out.ends_with("\nzygo: verification: no head commit"), "{out}");
    // `dispositions` at its default `enforce` refuses; the reply names both.
    std::fs::write(&f.paths.config_file, "").unwrap();
    let out = f.keep(2, None).unwrap_err();
    assert!(out.starts_with("zygo: keep refused: no head commit"), "{out}");
    assert!(out.ends_with("\nzygo: verification: no head commit"), "{out}");
    std::fs::write(&f.paths.config_file, "[guards]\nverification = \"enforce\"\n").unwrap();
    let out = f.keep(2, None).unwrap_err();
    assert!(out.starts_with("zygo: keep refused: no head commit") && out.ends_with("; no head commit"), "{out}");
}

/// Acceptance 12: the precedence of each layer that a guard level has.
#[test]
fn level_precedence() {
    let repo_file = "version = 1\n[guards]\nverification = \"enforce\"\n";
    assert_eq!(Fx::new(&[], "").level(), Level::Notify, "built-in");
    assert_eq!(Fx::new(&[], "[guards]\nverification = \"monitor\"\n").level(), Level::Monitor, "user");
    let f = Fx::new(&[(".zygo.toml", repo_file)], "[guards]\nverification = \"monitor\"\n");
    assert_eq!(f.level(), Level::Enforce, "the repository file is above the user config");
    std::fs::write(f.sd.overrides_json(), r#"{"guards":{"verification":"monitor"}}"#).unwrap();
    assert_eq!(f.level(), Level::Monitor, "the session override is above the repository file");

    let f = Fx::new(&[], "[guards]\nmin_level = \"notify\"\nverification = \"monitor\"\n");
    assert_eq!(f.level(), Level::Notify, "min_level lifts the config");
    std::fs::write(f.sd.overrides_json(), r#"{"guards":{"verification":"monitor"}}"#).unwrap();
    assert_eq!(f.level(), Level::Notify, "and the session override");

    let team = |f: &Fx, text: &str| std::fs::write(f.sd.root.join("team.toml"), text).unwrap();
    let f = Fx::new(&[], "");
    team(&f, "[guards]\nverification = \"enforce\"\n");
    assert_eq!(f.level(), Level::Enforce, "team is above the built-in default");
    std::fs::write(&f.paths.config_file, "[guards]\nverification = \"monitor\"\n").unwrap();
    assert_eq!(f.level(), Level::Monitor, "user is above team");
    team(&f, "[guards]\nmin_level = \"enforce\"\n");
    assert_eq!(f.level(), Level::Enforce, "the team floor");

    let f = Fx::new(&[], "[guards\n");
    assert_eq!(f.level(), Level::Enforce, "a config that does not load");
    let _ = &f.t;
}
