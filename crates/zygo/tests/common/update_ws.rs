#![allow(dead_code)] // each test binary uses a part of this module

//! The `ws run` side of the update test targets: one loadout member pane run with the update check on.

use crate::common;
use crate::common::workspace::{Guarded, Harness, WS_ID};
use crate::update_common::*;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;
use zygo_core::Agent;
use zygo_workspace::state::{MemberRecord, MemberState, Pane, PaneKind};

/// `f` while `COPY_LOCK` is held: every spawn and fork of this module runs under it (D8).
pub fn locked<R>(f: impl FnOnce() -> R) -> R {
    let _g = COPY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

/// `c` with the update check on: the harness opt-out removed, the fixture release base, and a TTY assumed (D7).
pub fn checked(mut c: Command, base: &OsStr) -> Command {
    c.env_remove("ZYGO_NO_UPDATE_CHECK").env("ZYGO_RELEASE_BASE", base).env("ZYGO_TEST_ASSUME_TTY", "1");
    c
}

pub fn update_json(h: &Harness) -> PathBuf {
    h.paths.cache_dir.join("update.json")
}

/// The record that `up` writes for a new loadout member (`zygo-workspace/src/up.rs:565-568`).
pub fn loadout_member() -> MemberRecord {
    let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
    r.state = MemberState::Running;
    r
}

/// The pane key of the `ws run` tests.
pub const KEY: &str = "kaaaaaaaa";

/// What one `ws run` of the member pane gave.
pub struct Run {
    pub o: Output,
    pub out: PathBuf,
    pub took: Duration,
}

/// `exe ws run` of a loadout member pane (the record that `up` writes, W§8.1 step 8), with `answer` on stdin and
/// `extra` in the environment. With `check`, the update check is on (fixture `base`); else the harness opt-out
/// stays. `exe` is a `setup()` copy for each answer that can install.
pub fn ws_run_member(h: &Harness, exe: &Path, base: &OsStr, check: bool, answer: &[u8], extra: &[(&str, &OsStr)]) -> Run {
    h.seed(WS_ID, &mut |w| {
        w.panes = vec![Pane { key: KEY.into(), cwd: h.repo(), kind: PaneKind::Agent("claude-code".parse::<Agent>().unwrap()), ..Default::default() }];
        w.members.clear();
        w.members.insert(KEY.into(), loadout_member());
    });
    let (out, stub) = h.stub("claude-code".parse::<Agent>().unwrap(), "a");
    let mut c = Command::new(exe);
    c.args(["ws", "run", "--ws-id", WS_ID, "--pane", KEY]).env_clear().envs(h.env()).envs(stub);
    if check {
        c = checked(c, base);
    }
    for (k, v) in extra {
        c.env(k, v);
    }
    c.current_dir(h.root()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let t0 = std::time::Instant::now();
    let mut child = locked(|| Guarded::spawn(c));
    common::write_stdin(child.stdin().unwrap(), answer);
    let o = child.output("ws run");
    Run { o, out, took: t0.elapsed() }
}

/// The member started and ended as a normal `ws run`: exit 0 (the test shell after the member), the agent ran, its
/// record does not stay `running` without a launcher, and `ZYGO_RELAUNCHED` reached neither the agent nor the
/// shell (AU64).
pub fn assert_member_ran(h: &Harness, r: &Run) {
    let e = err(&r.o);
    assert_eq!(r.o.status.code(), Some(0), "{e}");
    assert!(r.out.join("argv.json").exists(), "the agent did not start: {e}");
    assert_ne!(h.store(WS_ID).read().unwrap().unwrap().members[KEY].state, MemberState::Running);
    let agent = std::fs::read_to_string(r.out.join("env.json")).unwrap();
    assert!(!agent.contains("ZYGO_RELAUNCHED"), "{agent}");
    let shell = std::fs::read_to_string(h.root().join("shell/env")).unwrap();
    assert!(!shell.lines().any(|l| l.starts_with("ZYGO_RELAUNCHED=")), "{shell}");
}
