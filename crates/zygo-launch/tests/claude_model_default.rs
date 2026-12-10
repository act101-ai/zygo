//! LM-1 (`[phase6:5]`, auth providers design A§5.4): a zygo session's `/model` leaves the operator's default model as it
//! was. Claude Code's `/model <name>` saves the name in the user settings file of its config folder; the launcher gives
//! `model` back when the agent ends. The stub agent writes `model` when `ZYGO_STUB_SET_MODEL` is set (as `/model` does).
//! Each case runs in login mode and in key mode. No process-environment change.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::path::PathBuf;

use harness::*;
use serde_json::{json, Value};

/// The launch mode of a case: a pool member (login mode, A§5.8) or an `anthropic` key (key mode, A§5.4).
#[derive(Clone, Copy, Debug)]
enum Mode {
    Login,
    Key,
}

const OTHERS: &str = r#"{
  "theme": "dark",
  "model": "opus",
  "permissions": { "allow": ["Bash(ls)"] },
  "n": 1
}
"#;

struct Done {
    run: Run,
    /// The user settings file of the launch (the config folder's `settings.json`).
    file: PathBuf,
}

/// One launch with the settings file `initial` (none: no file), the agent writing `set` as `model` (none: it writes
/// nothing), and the file at `mode_bits`. `account`: profile `w` with `claude_account = "work"` (key mode only: a
/// profile is not applied to a pool member).
fn launch_case(rig: &Rig, mode: Mode, account: bool, initial: Option<&str>, set: Option<&str>) -> Done {
    let dir = if account {
        let d = rig.paths.claude_account_dir("work");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&rig.paths.config_file, "[profile.w]\nclaude_account = \"work\"\n").unwrap();
        d
    } else {
        rig.user.join(".claude")
    };
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    if let Some(t) = initial {
        std::fs::write(&file, t).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
        }
    }
    let run = launch(rig, &claude(rig), CLAUDE_VERSION, |o| {
        o.env.0.push(("ANTHROPIC_API_KEY".into(), ["stub", "key"].join("-").into()));
        o.pool_member = matches!(mode, Mode::Login);
        if account {
            o.profile = Some("w".into());
        }
        if let Some(v) = set {
            o.env.0.push(("ZYGO_STUB_SET_MODEL".into(), v.into()));
        }
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    // The mode is the one the case names: key mode gives the key helper, login mode does not.
    assert_eq!(run.cap.settings.get("apiKeyHelper").is_some(), matches!(mode, Mode::Key), "{mode:?}");
    Done { run, file }
}

fn parsed(p: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

#[cfg(unix)]
fn mode_bits(p: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

const MODES: [Mode; 2] = [Mode::Login, Mode::Key];

#[test] // (1) the agent sets `lead`: `model` is `opus` again, every other key and the file mode as before
fn model_is_given_back_and_other_keys_and_the_mode_stay() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, Some(OTHERS), Some("lead"));
        assert_eq!(parsed(&d.file), parsed_text(OTHERS), "{mode:?}");
        assert_eq!(parsed(&d.file)["model"], json!("opus"));
        #[cfg(unix)]
        assert_eq!(mode_bits(&d.file), 0o640, "{mode:?}");
        let left: Vec<String> =
            std::fs::read_dir(d.file.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["settings.json"], "{mode:?}: no temporary file is left");
    }
}

fn parsed_text(t: &str) -> Value {
    serde_json::from_str(t).unwrap()
}

#[test] // (2) no `model` key at launch: the key is absent at the end, the other keys stay
fn model_key_is_removed_when_there_was_none() {
    for mode in MODES {
        let rig = rig();
        let start = r#"{ "theme": "dark", "n": 1 }"#;
        let d = launch_case(&rig, mode, false, Some(start), Some("lead"));
        assert_eq!(parsed(&d.file), parsed_text(start), "{mode:?}");
        assert!(parsed(&d.file).get("model").is_none());
    }
}

#[test] // (3) no `settings.json` at launch: the session leaves no `model` key (the file the agent made stays)
fn no_file_at_launch_leaves_no_model_key() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, None, Some("lead"));
        assert_eq!(parsed(&d.file), json!({}), "{mode:?}");
    }
}

#[test] // (3) no file and the agent writes nothing: the launcher makes no file
fn no_file_and_no_write_makes_no_file() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, None, None);
        assert!(!d.file.exists(), "{mode:?}");
    }
}

#[test] // (4) the agent leaves `model` as it was: the file is not written (same inode and modification time)
fn unchanged_model_means_no_write() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, Some(OTHERS), None);
        assert_eq!(std::fs::read_to_string(&d.file).unwrap(), OTHERS);
        let before = std::fs::metadata(&d.file).unwrap();
        let d2 = launch_case_again(&rig, mode, &d.file);
        let after = std::fs::metadata(&d2).unwrap();
        assert_eq!(before.modified().unwrap(), after.modified().unwrap(), "{mode:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(before.ino(), after.ino(), "{mode:?}");
        }
    }
}

/// A second launch on the same rig and file, the agent writing nothing; gives the file.
fn launch_case_again(rig: &Rig, mode: Mode, file: &std::path::Path) -> PathBuf {
    let run = launch(rig, &claude(rig), CLAUDE_VERSION, |o| {
        o.env.0.push(("ANTHROPIC_API_KEY".into(), ["stub", "key"].join("-").into()));
        o.pool_member = matches!(mode, Mode::Login);
    });
    assert_eq!(run.code, 0, "{}", run.stderr);
    file.to_path_buf()
}

#[test] // (4) the agent sets `model` to the value it had: the file is not written either
fn same_value_written_by_the_agent_means_no_write_by_the_launcher() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, Some(OTHERS), Some("opus"));
        // The stub rewrote the file (pretty form); the launcher added nothing: `model` is `opus`, the keys are the same.
        assert_eq!(parsed(&d.file), parsed_text(OTHERS), "{mode:?}");
    }
}

#[test] // (5) another writer set a name that is no model name of the session: it is kept
fn a_name_that_is_not_a_session_role_is_kept() {
    for mode in MODES {
        let rig = rig();
        let d = launch_case(&rig, mode, false, Some(OTHERS), Some("sonnet"));
        assert_eq!(parsed(&d.file)["model"], json!("sonnet"), "{mode:?}");
        assert_eq!(parsed(&d.file)["theme"], json!("dark"));
    }
}

#[test] // (6) with `claude_account` the rule applies to the account folder; `~/.claude/settings.json` is not touched
fn account_folder_is_restored_and_the_home_file_is_not_touched() {
    let rig = rig();
    let home_file = rig.user.join(".claude/settings.json");
    std::fs::create_dir_all(home_file.parent().unwrap()).unwrap();
    let home_bytes = "not json {";
    std::fs::write(&home_file, home_bytes).unwrap();
    let home_before = std::fs::metadata(&home_file).unwrap();
    let d = launch_case(&rig, Mode::Key, true, Some(OTHERS), Some("lead"));
    assert_eq!(d.file, rig.paths.claude_account_dir("work").join("settings.json"));
    assert_eq!(parsed(&d.file), parsed_text(OTHERS));
    assert_eq!(std::fs::read_to_string(&home_file).unwrap(), home_bytes);
    assert_eq!(std::fs::metadata(&home_file).unwrap().modified().unwrap(), home_before.modified().unwrap());
    assert!(!d.run.stderr.contains("model"), "{}", d.run.stderr);
}

#[test] // a settings file that is not a JSON object is left as it is
fn a_file_that_is_not_a_json_object_is_left_alone() {
    for mode in MODES {
        let rig = rig();
        let bad = "[1, 2";
        let d = launch_case(&rig, mode, false, Some(bad), None);
        assert_eq!(std::fs::read_to_string(&d.file).unwrap(), bad, "{mode:?}");
    }
}

// D5: overlapping launchers on one config folder. One test process acts as two launchers through `Entry`.
#[cfg(unix)]
mod overlap {
    use super::*;
    use zygo_launch::client::claude_code::model_default::{Entry, ModelDefault};

    struct Sleeper(std::process::Child);
    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// A live process as a launcher.
    fn launcher() -> (Sleeper, Entry) {
        let c = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = c.id() as i32;
        let token = zygo_hooks::bg::start_token(pid).unwrap();
        (Sleeper(c), Entry { pid, token })
    }

    struct Folders {
        _t: tempfile::TempDir,
        file: PathBuf,
        cache: PathBuf,
    }

    fn folders(initial: Option<&str>) -> Folders {
        let t = tempfile::tempdir().unwrap();
        let conf = t.path().join("conf");
        std::fs::create_dir_all(&conf).unwrap();
        let file = conf.join("settings.json");
        if let Some(s) = initial {
            std::fs::write(&file, s).unwrap();
        }
        let cache = t.path().join("cache");
        Folders { _t: t, file, cache }
    }

    type Lines = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

    fn start(e: &Folders, who: &Entry) -> (ModelDefault, Lines) {
        start_with(e, who, &["lead"])
    }

    fn start_with(e: &Folders, who: &Entry, names: &[&str]) -> (ModelDefault, Lines) {
        let lines: Lines = Default::default();
        let l = lines.clone();
        let g = ModelDefault::start(
            e.file.clone(),
            &e.cache,
            Some(who.clone()),
            names.iter().map(|n| n.to_string()).collect(),
            Box::new(move |s, _| l.borrow_mut().push(s.into())),
        )
        .unwrap();
        (g, lines)
    }

    fn set(e: &Folders, m: &str) {
        let mut v = parsed(&e.file);
        v["model"] = json!(m);
        std::fs::write(&e.file, serde_json::to_vec(&v).unwrap()).unwrap();
    }

    fn model(e: &Folders) -> Value {
        parsed(&e.file)["model"].clone()
    }

    fn record_of(e: &Folders) -> PathBuf {
        std::fs::read_dir(e.cache.join("model-default"))
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|x| x == "json"))
            .unwrap()
    }

    #[test]
    fn a_then_b_exit_in_start_order() {
        let e = folders(Some(OTHERS));
        let ((_sa, a), (_sb, b)) = (launcher(), launcher());
        let (ga, _) = start(&e, &a);
        set(&e, "lead");
        let (gb, _) = start(&e, &b);
        drop(ga);
        assert_eq!(model(&e), json!("lead"), "another live launcher remains: nothing is written");
        drop(gb);
        assert_eq!(model(&e), json!("opus"));
    }

    #[test]
    fn the_last_launcher_restores_a_role_name_of_another_session() {
        let e = folders(Some(OTHERS));
        let ((_sa, a), (_sb, b)) = (launcher(), launcher());
        let (ga, _) = start_with(&e, &a, &["lead", "fast"]);
        let (gb, _) = start_with(&e, &b, &["lead", "fast", "reviewer"]);
        set(&e, "reviewer");
        drop(gb);
        assert_eq!(model(&e), json!("reviewer"), "another live launcher remains: nothing is written");
        drop(ga);
        assert_eq!(model(&e), json!("opus"), "the record holds the names of B");
    }

    #[test]
    fn a_record_with_no_names_is_still_read() {
        let e = folders(Some(OTHERS));
        let (_sa, a) = launcher();
        let ga = start(&e, &a).0;
        set(&e, "lead");
        let rec = record_of(&e);
        let mut r = parsed(&rec);
        r.as_object_mut().unwrap().remove("names");
        std::fs::write(&rec, serde_json::to_vec(&r).unwrap()).unwrap();
        drop(ga);
        assert_eq!(model(&e), json!("opus"));
    }

    #[test]
    fn b_exits_first() {
        let e = folders(Some(OTHERS));
        let ((_sa, a), (_sb, b)) = (launcher(), launcher());
        let (ga, _) = start(&e, &a);
        set(&e, "lead");
        let (gb, _) = start(&e, &b);
        drop(gb);
        assert_eq!(model(&e), json!("lead"));
        drop(ga);
        assert_eq!(model(&e), json!("opus"));
    }

    #[test]
    fn a_dead_launcher_record_is_taken_over_with_its_original() {
        let e = folders(Some(OTHERS));
        let (sa, a) = launcher();
        let ga = start(&e, &a).0;
        set(&e, "lead");
        // The launcher is killed: no restore. `forget` keeps its Drop from running.
        std::mem::forget(ga);
        drop(sa);
        let (_sb, b) = launcher();
        drop(start(&e, &b).0);
        assert_eq!(model(&e), json!("opus"));
    }

    #[test]
    fn a_live_process_id_with_another_start_token_is_dead() {
        let e = folders(Some(OTHERS));
        let (_sa, a) = launcher();
        let ga = start(&e, &a).0;
        set(&e, "lead");
        std::mem::forget(ga);
        let rec = record_of(&e);
        let mut r = parsed(&rec);
        r["launchers"][0]["token"] = json!("1");
        std::fs::write(&rec, serde_json::to_vec(&r).unwrap()).unwrap();
        let (_sb, b) = launcher();
        drop(start(&e, &b).0);
        assert_eq!(model(&e), json!("opus"));
    }

    #[test]
    fn a_start_on_a_role_name_with_no_record_keeps_no_original() {
        let e = folders(Some(OTHERS));
        set(&e, "lead");
        let (_sa, a) = launcher();
        let (g, lines) = start(&e, &a);
        assert_eq!(lines.borrow().len(), 1, "one warning line");
        drop(g);
        assert_eq!(model(&e), json!("lead"));
    }

    #[test]
    fn only_settings_json_is_written_in_the_config_folder() {
        let e = folders(Some(OTHERS));
        let (_sa, a) = launcher();
        let (g, _) = start(&e, &a);
        set(&e, "lead");
        drop(g);
        let left: Vec<String> =
            std::fs::read_dir(e.file.parent().unwrap()).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["settings.json"]);
    }

    #[test]
    fn a_bad_record_falls_back_to_the_session_start_value() {
        let e = folders(Some(OTHERS));
        let (_sa, a) = launcher();
        let (_sb, b) = launcher();
        let (ga, _) = start(&e, &a);
        std::fs::write(record_of(&e), "{bad").unwrap();
        let (gb, lines) = start(&e, &b);
        assert_eq!(lines.borrow().len(), 1, "one log line");
        set(&e, "lead");
        drop(gb);
        assert_eq!(model(&e), json!("opus"), "the session restores the value it found");
        drop(ga);
    }

    // D19: a dead launcher's stale original does not overwrite a later user choice.
    #[test]
    fn a_takeover_with_no_live_launcher_and_a_plain_value_takes_that_value_as_the_original() {
        let e = folders(Some(OTHERS));
        let (sa, a) = launcher();
        let ga = start(&e, &a).0;
        set(&e, "lead");
        std::mem::forget(ga);
        drop(sa);
        // A plain `claude` run: the user picks a model that is not a role name.
        set(&e, "sonnet");
        let (_sb, b) = launcher();
        let (gb, _) = start(&e, &b);
        set(&e, "lead");
        drop(gb);
        assert_eq!(model(&e), json!("sonnet"));
    }

    // D19: one settings file has one record, whatever path form names its folder.
    #[test]
    fn a_symlinked_config_folder_with_no_file_has_one_record() {
        let e = folders(None);
        let link = e.file.parent().unwrap().parent().unwrap().join("link");
        std::os::unix::fs::symlink(e.file.parent().unwrap(), &link).unwrap();
        let (_sa, a) = launcher();
        let (_sb, b) = launcher();
        let via_link = Folders { _t: tempfile::tempdir().unwrap(), file: link.join("settings.json"), cache: e.cache.clone() };
        let (_ga, _) = start(&e, &a);
        let (_gb, _) = start(&via_link, &b);
        let records =
            std::fs::read_dir(e.cache.join("model-default")).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "json")).count();
        assert_eq!(records, 1);
    }

    // D19: a launcher whose liveness cannot be told (no `ps`) counts as alive. The scenario runs in a child process
    // with an empty PATH; the launcher entry holds this process id and a `ps` form token.
    #[test]
    fn a_launcher_whose_liveness_cannot_be_told_stays_in_the_record() {
        if std::env::var_os("ZYGO_TEST_NO_PS").is_none() {
            let empty = tempfile::tempdir().unwrap();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "overlap::a_launcher_whose_liveness_cannot_be_told_stays_in_the_record", "--nocapture"])
                .env("ZYGO_TEST_NO_PS", "1")
                .env("PATH", empty.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            return;
        }
        let e = folders(Some(OTHERS));
        let a = Entry { pid: std::process::id() as i32, token: "Mon Jan  1 00:00:00 2000".into() };
        let b = Entry::current().unwrap();
        let ga = start(&e, &a).0;
        set(&e, "lead");
        std::mem::forget(ga);
        let (gb, _) = start(&e, &b);
        drop(gb);
        assert_eq!(model(&e), json!("lead"), "launcher A may be alive: nothing is restored");
    }
}
