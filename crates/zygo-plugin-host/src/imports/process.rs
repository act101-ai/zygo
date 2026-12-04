//! The rights `exec` and `git` (PH§6.6): a program runs with no shell, its input given and its output taken through
//! pipes, and is killed at the deadline of the call.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::env::Grant;
use super::roots::{self, Access};
use super::ProcessOutput;

/// The most bytes of standard output, and of standard error, that a plugin gets from one program.
pub(crate) const MAX_OUTPUT: u64 = 8 << 20;

/// The variables of zygo's environment that a program of `exec` gets, besides `PATH` (the search path). No other
/// variable passes, so no key or token reaches a plugin (PH-C7).
const PASSED: &[&str] = &["HOME", "LANG", "TERM"];

/// `exec.run`: a program that the manifest names (`exec = ["tmux"]`), found on the search `PATH`, with no shell and
/// with only the variables `PATH`, `HOME`, `LANG` and `TERM`.
pub(crate) fn exec(g: &Grant, program: &str, args: &[String], stdin: Vec<u8>, deadline: Duration) -> Result<ProcessOutput, String> {
    if !g.exec.iter().any(|p| p == program) {
        return Err(format!("exec {program}: not declared in the manifest (exec = [...])"));
    }
    let search = g.env.exec_path.clone().or_else(|| std::env::var_os("PATH")).unwrap_or_default();
    let path = find(program, &search).ok_or_else(|| format!("exec {program}: not found on PATH"))?;
    let mut cmd = Command::new(path);
    cmd.args(args).env_clear().env("PATH", &search);
    for key in PASSED {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    run(cmd, stdin, deadline, &format!("exec {program}"))
}

/// `git.run`: git through the given builder, in a folder of one of the plugin's roots.
pub(crate) fn git(g: &Grant, dir: &str, args: &[String], deadline: Duration) -> Result<ProcessOutput, String> {
    if !g.git {
        return Err("right git is not granted: the manifest does not declare git = true".to_string());
    }
    let (folder, _) = roots::resolve(g, dir, Access::Read)?;
    if !folder.is_dir() {
        return Err(format!("git: {dir} is not a folder"));
    }
    let mut cmd = (g.env.git)(&folder);
    cmd.args(args);
    run(cmd, Vec::new(), deadline, "git")
}

/// The file of a program name on a search path. A name with a path separator is not a program name; a relative
/// entry of the search path is skipped, so the working folder is never searched.
fn find(program: &str, search: &OsString) -> Option<PathBuf> {
    if program.is_empty() || program == "." || program == ".." || program.contains(['/', '\\']) {
        return None;
    }
    std::env::split_paths(search).filter(|dir| dir.is_absolute()).find_map(|dir| candidates(&dir, program).into_iter().find(|p| runnable(p)))
}

#[cfg(unix)]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    vec![dir.join(program)]
}

#[cfg(not(unix))]
fn candidates(dir: &Path, program: &str) -> Vec<PathBuf> {
    vec![dir.join(format!("{program}.exe")), dir.join(program)]
}

#[cfg(unix)]
fn runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()
}

/// Read a pipe on a thread: the first [`MAX_OUTPUT`] bytes, and whether there was more. The rest is read and
/// dropped, so the program does not block on a full pipe.
fn reader(pipe: Option<impl Read + Send + 'static>, tx: mpsc::Sender<(bool, Vec<u8>, bool)>, stdout: bool) {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut over = false;
        if let Some(mut p) = pipe {
            let _ = (&mut p).take(MAX_OUTPUT).read_to_end(&mut buf);
            over = std::io::copy(&mut p, &mut std::io::sink()).is_ok_and(|n| n > 0);
        }
        let _ = tx.send((stdout, buf, over));
    });
}

/// Run a command with `stdin` as its input, and take its status and output. Past `deadline` the program is killed.
fn run(mut cmd: Command, stdin: Vec<u8>, deadline: Duration, what: &str) -> Result<ProcessOutput, String> {
    let end = Instant::now() + deadline;
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{what}: cannot start: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        std::thread::spawn(move || {
            let _ = pipe.write_all(&stdin);
        });
    }
    let (tx, rx) = mpsc::channel();
    reader(child.stdout.take(), tx.clone(), true);
    reader(child.stderr.take(), tx, false);

    let late = || format!("{what}: past the time limit of {} ms; stopped", deadline.as_millis());
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(2)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(late());
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{what}: {e}"));
            }
        }
    };
    let mut out = ProcessOutput { status: status.code().unwrap_or(-1), stdout: Vec::new(), stderr: Vec::new() };
    for _ in 0..2 {
        let (is_stdout, bytes, over) = rx.recv_timeout(end.saturating_duration_since(Instant::now())).map_err(|_| late())?;
        if over {
            return Err(format!("{what}: output larger than {MAX_OUTPUT} bytes"));
        }
        if is_stdout {
            out.stdout = bytes;
        } else {
            out.stderr = bytes;
        }
    }
    Ok(out)
}
