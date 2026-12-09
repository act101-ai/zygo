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
