//! Shaping fixture harness (O§8.1): reads the cases under `fixtures/shaping/<shaper>/<case>/`.
//! A test binary uses it with `mod common { pub mod shaping; }`.
//!
//! The filters of the plugin `zygo-shaping` (PH-20) are here too, built from their source for the build machine with the
//! core types in the place of the plugin's own ([`dedup`], [`runner`]): the checks of a view that need the plugin's
//! hidden forms read them, as they read the core filters before the move.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub use zygo_results::shape::command::Runner;
pub use zygo_results::shape::{Shaper, Step};

#[path = "../../../../plugins/zygo-shaping/src/dedup.rs"]
pub mod dedup;
#[path = "../../../../plugins/zygo-shaping/src/note.rs"]
pub mod note;
#[path = "../../../../plugins/zygo-shaping/src/runner.rs"]
pub mod runner;

/// Steps 1-4 of the pipeline (O§7.3) with the filters of the built `zygo-shaping` (`trim::test_default_set`), as the
/// trim hook runs them for a session with the default set.
pub fn run(raw: &str, si: &zygo_results::shape::ShapeInput) -> zygo_results::shape::Shaped {
    let mut filters = zygo_hooks::trim::test_default_set::filters();
    let mut dyns: Vec<&mut dyn zygo_results::shape::Filter> = filters.iter_mut().map(|f| &mut **f as &mut dyn zygo_results::shape::Filter).collect();
    zygo_results::shape::run_with(raw, si, "", &mut dyns).0
}

/// One case folder: `meta.json`, `stdout`, `stderr` and `must_keep`.
pub struct Case {
    pub dir: PathBuf,
    pub shaper: String,
    pub name: String,
    pub meta: Value,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The `must_keep` lines: split on `\n`, empty items dropped, `\r` kept.
    pub must_keep: Vec<String>,
}

/// The repository root.
pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The shaping fixture folder.
pub fn root() -> PathBuf {
    repo().join("fixtures/shaping")
}

/// Every case under `fixtures/shaping/`, or only those of `shaper`.
pub fn cases(shaper: Option<&str>) -> Vec<Case> {
    cases_in(&root(), shaper)
}

/// The sorted subfolders of `dir`; none when `dir` is missing.
fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<PathBuf> = rd.map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn file_name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

/// The cases in `root/<shaper>/<case>/`, sorted by shaper then case. Panics naming the path
/// when a file is missing or `meta.json` is not JSON.
pub fn cases_in(root: &Path, shaper: Option<&str>) -> Vec<Case> {
    let mut out = vec![];
    for s in subdirs(root) {
        if shaper.is_some_and(|want| file_name(&s) != want) {
            continue;
        }
        for dir in subdirs(&s) {
            let mp = dir.join("meta.json");
            let meta = serde_json::from_slice(&read(&mp)).unwrap_or_else(|e| panic!("{}: {e}", mp.display()));
            let must_keep = String::from_utf8_lossy(&read(&dir.join("must_keep"))).split('\n').filter(|l| !l.is_empty()).map(String::from).collect();
            out.push(Case {
                shaper: file_name(&s),
                name: file_name(&dir),
                meta,
                stdout: read(&dir.join("stdout")),
                stderr: read(&dir.join("stderr")),
                must_keep,
                dir,
            });
        }
    }
    out
}

fn template(p: &str) -> Value {
    serde_json::from_slice(&read(&repo().join(p))).unwrap()
}

/// The OpenCode 2 `execute.after` payload of a `shell` call, as the V2 plugin sends it to `zygo hook trim` (OpenCode 2
/// design V§6.4.2), built inline: the command `command` and the output text `text`.
pub fn v2_shell_after(command: &str, text: &str) -> Value {
    json!({
        "input": {"tool": "shell", "sessionID": "ses-2", "callID": "toolu_1", "agent": "build", "args": {"command": command}, "status": "completed"},
        "output": {"output": text},
        "cwd": "/r",
    })
}

/// The V2 plugin's `execute.after` payload of the recorded `shell` call (`fixtures/opencode/plugin-hooks.json`).
pub fn recorded_shell_after() -> Value {
    let h = template("fixtures/opencode/plugin-hooks.json");
    let e = &h["tool.execute.after"]["first"]["event"];
    v2_shell_after(e["input"]["command"].as_str().unwrap(), e["result"]["output"]["output"].as_str().unwrap())
}

/// A `PostToolUse` or `PostToolUseFailure` hook input in the shape of the case's `agent`,
/// built from the recorded fixture of that shape with the command and output fields replaced.
pub fn hook_input(c: &Case) -> Value {
    let command = c.meta["command"].clone();
    let id = json!(format!("toolu_shaping_{}_{}", c.shaper, c.name));
    let stdout = String::from_utf8_lossy(&c.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&c.stderr).into_owned();
    if c.meta["agent"] == "opencode" {
        let mut v = v2_shell_after(command.as_str().unwrap(), &format!("{stdout}{stderr}"));
        v["input"]["callID"] = id;
        return v;
    }
    let mut v = if c.meta["event"] == "PostToolUseFailure" {
        let mut v = template("fixtures/claude-code/live/p-n24-1-exit.json");
        v["error"] = json!(stdout);
        v
    } else {
        let mut v = template("fixtures/claude-code/hooks/PostToolUse-Bash-main.json");
        v["tool_response"]["stdout"] = json!(stdout);
        v["tool_response"]["stderr"] = json!(stderr);
        v
    };
    v["tool_input"]["command"] = command;
    v["tool_use_id"] = id;
    v
}
