//! K§6.1.3 `prepare_resume` (CC-9): the resume preparation of `ws.rs:405`-`:439` at `a06b96b2` (AU61, PW16, D8).
#![cfg(unix)]

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use zygo_core::Agent;
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_launch::{ResumeCtx, Resumed};

fn agent(id: &str) -> Agent {
    id.parse().unwrap()
}

/// An executable file `dir/name`.
fn program(dir: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn env(path: &Path, more: &[(&str, &str)]) -> Env {
    let mut rows = vec![(OsString::from("PATH"), path.as_os_str().to_os_string())];
    rows.extend(more.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
    Env(rows)
}

#[test] // AU61, PW16: the saved config folder replaces the variable; the saved program runs when PATH has none
fn claude_code_resume_sets_the_saved_config_folder_and_runs_the_saved_program() {
    let t = tempfile::tempdir().unwrap();
    let empty = t.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let saved = program(&t.path().join("saved"), "claude");
    let dir = t.path().join("cc");
    let mut e = env(&empty, &[("CLAUDE_CONFIG_DIR", "/elsewhere")]);
    let a = adapter_for(agent("claude-code"), t.path().join("zygo"));
    let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: Some(dir.as_path()), program: Some(saved.as_path()) });
    let Resumed::Adapter(b) = r else { panic!("not the saved program's adapter") };
    assert_eq!(b.program(), saved.to_str().unwrap());
    assert_eq!(b.agent(), agent("claude-code"));
    assert_eq!(e.0, env(&empty, &[("CLAUDE_CONFIG_DIR", dir.to_str().unwrap())]).0);
}

#[test] // AU61: no saved folder removes the variable; a program on PATH keeps the adapter
fn claude_code_resume_without_a_saved_folder_removes_the_variable_and_keeps_the_program_on_path() {
    let t = tempfile::tempdir().unwrap();
    let bin = t.path().join("bin");
    program(&bin, "claude");
    let saved = program(&t.path().join("saved"), "claude");
    let mut e = env(&bin, &[("CLAUDE_CONFIG_DIR", "/elsewhere")]);
    let a = adapter_for(agent("claude-code"), t.path().join("zygo"));
    let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
    assert!(matches!(r, Resumed::Keep));
    assert_eq!(e.0, env(&bin, &[]).0);
}

#[test] // D8: OpenCode asks the caller for the program folder of the saved program; no config folder (AU61)
fn opencode_resume_asks_for_the_program_folder_of_the_saved_program() {
    let t = tempfile::tempdir().unwrap();
    let empty = t.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let saved = program(&t.path().join("saved"), "opencode");
    let mut e = env(&empty, &[]);
    let a = adapter_for(agent("opencode"), t.path().join("zygo"));
    let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
    let Resumed::ProgramFolder(p) = r else { panic!("no program folder") };
    assert_eq!(p, saved);
    assert_eq!(e.0, env(&empty, &[]).0);
    // A program on PATH: no program folder.
    let bin = t.path().join("bin");
    program(&bin, "opencode");
    let mut e = env(&bin, &[]);
    let r = a.prepare_resume(&mut ResumeCtx { env: &mut e, cwd: t.path(), config_dir: None, program: Some(saved.as_path()) });
    assert!(matches!(r, Resumed::Keep));
}
