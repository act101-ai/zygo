//! `zygo session find` (zygo-restore R9, design §4.5, §8 A6): the folder lookup with a scratch state folder, and on
//! Linux the pid lookup through a parent process. No test starts an agent.

use std::path::Path;

use zygo::cmd::session::{find, find_in};
use zygo_core::paths::Paths;
use zygo_core::restore_record::{RestoreRecord, RestoreStore};

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

fn rec(id: &str, folder: &Path) -> RestoreRecord {
    RestoreRecord {
        zygo_session: id.into(),
        agent: "opencode".into(),
        agent_session: Some(format!("ses_{id}")),
        account: None,
        profile: None,
        folder: folder.into(),
        branch: None,
        args: vec![],
        launcher_pid: 999_999_999,
        launcher_token: Some("1".into()),
        started: 1,
        ending: None,
        written: 1,
        flags: vec![],
        resuming: None,
        agent_pid: None,
        agent_token: None,
        name: None,
        transport_override: None,
        style_override: None,
        work_size_override: None,
        role_effort_override: Default::default(),
    }
}

#[test]
fn find_in_takes_the_folder_and_below_not_beside() {
    let records = [rec("in", Path::new("/a/b")), rec("below", Path::new("/a/b/c")), rec("beside", Path::new("/a/bc")), rec("up", Path::new("/a"))];
    let ids: Vec<String> = find_in(&records, &|_| false, Path::new("/a/b")).into_iter().map(|f| f.zygo_session).collect();
    assert_eq!(ids, ["below", "in"]);
}

#[test]
fn find_in_marks_live_sessions() {
    let records = [rec("x", Path::new("/a")), rec("y", Path::new("/a"))];
    let found = find_in(&records, &|id| id == "y", Path::new("/a"));
    assert_eq!(found.iter().map(|f| (f.zygo_session.as_str(), f.live)).collect::<Vec<_>>(), [("x", false), ("y", true)]);
}

fn run(root: &Path, cwd: &Path, target: &str) -> (i32, String, String) {
    let (mut out, mut err) = (String::new(), String::new());
    let code = find(&paths(root), cwd, target, &mut out, &mut err);
    (code, out, err)
}

#[test]
fn folder_lookup_reads_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let proj = root.join("proj");
    let sub = proj.join("sub");
    let beside = root.join("projx");
    for f in [&sub, &beside] {
        std::fs::create_dir_all(f).unwrap();
    }
    let store = RestoreStore::at(&paths(root));
    store.write(&rec("under", &sub)).unwrap();
    store.write(&rec("aside", &beside)).unwrap();
    let (code, out, _) = run(root, root, proj.to_str().unwrap());
    assert_eq!(code, 0);
    assert!(out.contains("under") && out.contains("ses_under") && out.contains("restorable"), "{out}");
    assert!(!out.contains("aside"), "{out}");
}

#[test]
fn relative_folder_starts_at_the_working_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let proj = root.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    RestoreStore::at(&paths(&root)).write(&rec("one", &proj)).unwrap();
    assert!(run(&root, &root, "proj").1.contains("one"));
    assert!(run(&root, &proj, ".").1.contains("one"));
    assert!(run(&root, &proj, "../proj/").1.contains("one"));
}

#[test]
fn missing_folder_finds_a_record_of_a_deleted_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let gone = root.join("gone/deep");
    RestoreStore::at(&paths(root)).write(&rec("old", &gone)).unwrap();
    let (code, out, _) = run(root, root, root.join("gone").to_str().unwrap());
    assert_eq!((code, out.contains("old")), (0, true));
}

#[test]
fn no_match_exits_1_with_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let (code, out, err) = run(dir.path(), dir.path(), "nowhere");
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(err.contains("no session in"), "{err}");
}

#[cfg(target_os = "linux")]
mod pid {
    use super::*;
    use std::process::{Child, Command};

    struct Kill(Child);
    impl Drop for Kill {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn child_pid_of(parent: u32) -> i32 {
        for _ in 0..200 {
            if let Ok(s) = std::fs::read_to_string(format!("/proc/{parent}/task/{parent}/children")) {
                if let Some(p) = s.split_whitespace().next() {
                    return p.parse().unwrap();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no child of {parent}");
    }

    #[test]
    fn child_of_a_session_process_resolves_to_the_session() {
        // `sleep 5; :` keeps the shell from exec-ing the sleep, so the sleep is a child of the shell.
        let parent = Kill(Command::new("sh").args(["-c", "sleep 5; :"]).env("ZYGO_SESSION", "01SESSIONID").spawn().unwrap());
        let child = child_pid_of(parent.0.id());
        let dir = tempfile::tempdir().unwrap();
        let (code, out, _) = run(dir.path(), dir.path(), &child.to_string());
        assert_eq!((code, out.trim()), (0, "01SESSIONID"));
    }

    #[test]
    fn grandchild_without_the_variable_resolves_through_its_parent() {
        // The middle shell sets the variable; the inner one clears it, so only the walk up can find it.
        let parent =
            Kill(Command::new("sh").args(["-c", "env -u ZYGO_SESSION sh -c 'sleep 5; :'; :"]).env("ZYGO_SESSION", "01WALKED").spawn().unwrap());
        let inner = child_pid_of(parent.0.id());
        let leaf = child_pid_of(inner as u32);
        let dir = tempfile::tempdir().unwrap();
        // The inner shell has no variable; its parent has.
        let (code, out, _) = run(dir.path(), dir.path(), &leaf.to_string());
        assert_eq!((code, out.trim()), (0, "01WALKED"));
    }

    #[test]
    fn process_that_does_not_exist_exits_1() {
        let dir = tempfile::tempdir().unwrap();
        let (code, _, err) = run(dir.path(), dir.path(), "2147483000");
        assert_eq!(code, 1);
        assert!(err.contains("no process"), "{err}");
    }
}
