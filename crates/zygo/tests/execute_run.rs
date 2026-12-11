//! The execute run through the `zygo` binary (L§6.12): the typed `execute-work` prompt starts it and `/clear` ends it.

mod common;

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use zygo_core::{session_dir::SessionDir, session_view::SessionView, Agent};

fn fixture(name: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hooks").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

/// The session directory `home/s` with a view of a lead session and no run record.
fn session(home: &Path) -> SessionDir {
    std::fs::write(home.join("config.toml"), "").unwrap();
    let sd = SessionDir::new(home.join("s"));
    sd.create().unwrap();
    SessionView { session: "S1".into(), agent: "claude-code".parse::<Agent>().unwrap(), main_role: "lead".into(), ..Default::default() }
        .save(&sd)
        .unwrap();
    sd
}

/// The `zygo` binary with a scratch home and no inherited `GIT_*` or `ZYGO_*` variable; `ZYGO_SESSION_DIR` is `sd`.
fn zygo(home: &Path, sd: &SessionDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("GIT_") || k.starts_with("ZYGO_")) {
            cmd.env_remove(k);
        }
    }
    cmd.env("HOME", home).env("LOCALAPPDATA", home).env("APPDATA", home).env("ZYGO_CONFIG", home.join("config.toml")).current_dir(home);
    cmd.env("ZYGO_SESSION_DIR", &sd.root);
    cmd
}

fn output(mut cmd: Command, stdin: &[u8]) -> (Option<i32>, String, String) {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), stdin);
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

fn hook(home: &Path, sd: &SessionDir, args: &[&str], input: &Value) -> (Option<i32>, String, String) {
    let mut cmd = zygo(home, sd);
    cmd.arg("hook").args(args);
    output(cmd, input.to_string().as_bytes())
}

#[test]
fn typed_execute_work_starts_the_run_and_clear_ends_it() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let sd = session(home);
    let run = sd.root.join("execute-run.json");
    assert!(!run.exists());
    // The typed skill passes to the model and starts the run.
    let mut prompt = fixture("UserPromptSubmit-main.json");
    prompt["prompt"] = json!("/act101:execute-work");
    prompt["cwd"] = json!(home.to_str().unwrap());
    let (code, out, err) = hook(home, &sd, &["prompt", "--agent", "claude-code"], &prompt);
    assert_eq!((code, out.as_str(), err.as_str()), (Some(0), "", ""));
    assert!(run.is_file());
    // `/clear` ends the run.
    let mut clear = fixture("SessionStart-main.json");
    clear["source"] = json!("clear");
    clear["cwd"] = json!(home.to_str().unwrap());
    let (code, _, err) = hook(home, &sd, &["session-start", "--agent", "claude-code"], &clear);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(!run.exists());
}
