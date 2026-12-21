//! D70 (session text design T§19): a Claude Code subagent cannot finish with background tasks still running.
//!
//! - `PreToolUse` of each `Bash` call of a subagent, foreground or background ([`pre_tool`]): the record `<session>/bg/<agent_id>/<u>.json`
//!   and, on unix, a tool input whose command is one mark line, then the original command byte for byte. The mark line
//!   runs `zygo bg-mark <u>.pgid` ([`mark`]), which writes the process group of the shell that runs the command.
//! - `SubagentStop` ([`subagent_stop`]): a running shell task of this subagent blocks the first stop. Each stop that
//!   passes (the second, or a first with no task) kills the recorded process groups, then removes the records.
//!
//! - `PostToolUse` of each `Bash` call of a subagent ([`post_tool`]): the live members of the call's recorded group go
//!   to `<u>.members` with their start tokens. At stop, a leaderless group with such a member that still lives is killed
//!   (D6 of backlog remediation 7).
//!
//! Windows has no process groups: there is no rewrite and no kill, only the record and the block at the first stop.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use zygo_core::esc;
use zygo_core::hook::{HookInput, HookOutput, HookReply};
use zygo_core::session_dir::SessionDir;

/// The hidden verb of the mark line.
pub const MARK_VERB: &str = "bg-mark";

/// The folder of the records under the session folder.
const DIR: &str = "bg";

/// The last sentence of the block reason.
const STOP_EACH: &str = "Stop each background task with your task-stop tool before you finish. A run you must wait for runs in the foreground.";

/// The most characters of a command in the block reason.
const SHOWN: usize = 200;

/// The record folder of the subagent `agent_id`; `None` for an id that fails the agent-name rule of the work log (1 to
/// 64 ASCII letters, digits, `_` and `-`).
pub fn agent_dir(sd: &SessionDir, agent_id: &str) -> Option<PathBuf> {
    name_ok(agent_id).then(|| sd.root.join(DIR).join(agent_id))
}

fn name_ok(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `s` as one POSIX shell word: in single quotes, each `'` as `'\''`.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The command that runs in place of `original`: the mark line, a line feed, then `original` unchanged. The original
/// runs in the same shell as before, so its shell, its functions and its quoting do not change.
pub fn rewritten_command(zygo: &Path, mark: &Path, original: &str) -> String {
    format!("{} {}\n{original}", mark_prefix(zygo), sh_quote(&mark.to_string_lossy()))
}

/// The start of every mark line: the quoted `zygo` path and the verb.
fn mark_prefix(zygo: &Path) -> String {
    format!("{} {MARK_VERB}", sh_quote(&zygo.to_string_lossy()))
}

/// The Claude Code `Bash(...)` allow rule that matches the mark line of each [`rewritten_command`] and nothing that
/// does not start with the same words (BG-PERM, `fixtures/claude-code/bg/`: with this rule a rewritten call gets the
/// permission decision of its original; Claude Code 2.1.340 still asks for a redirect, `$(...)`, a backquote form,
/// `;`, `&&` or a pipe after the prefix). `\`, `(` and `)` of the prefix are escaped.
pub fn mark_rule(zygo: &Path) -> String {
    let mut inner = String::new();
    for c in mark_prefix(zygo).chars() {
        if matches!(c, '\\' | '(' | ')') {
            inner.push('\\');
        }
        inner.push(c);
    }
    format!("Bash({inner}:*)")
}

/// The call of `input` when it is a subagent's `Bash` call, foreground or background: its record folder, a record name
/// and the command. A foreground call that Claude Code moves to the background by itself needs the record too.
fn background_call<'a>(input: &'a HookInput, sd: &SessionDir) -> Option<(PathBuf, String, &'a str)> {
    if input.event.as_deref() != Some("PreToolUse") || input.tool_name.as_deref() != Some("Bash") {
        return None;
    }
    let tin = input.tool_input.as_ref()?;
    let command = tin.get("command").and_then(Value::as_str)?;
    let dir = agent_dir(sd, input.agent_id.as_deref()?)?;
    let name = match input.raw.get("tool_use_id").and_then(Value::as_str) {
        Some(id) if name_ok(id) => id.to_string(),
        _ => {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            format!("t{nanos}-{}", std::process::id())
        }
    };
    Some((dir, name, command))
}

/// D6 of backlog remediation 7: the `PostToolUse` of a subagent's `Bash` call. When the call has a mark file
/// (`<u>.pgid`), each live member of its group is recorded in `<u>.members` with its process id and start token. The
/// call is named by `tool_use_id`, so a call whose id fails the name rule (recorded under a time name) records nothing.
/// Nothing is written for a lead call, a call with no mark file, or a group with no live member; on Windows never.
pub fn post_tool(input: &HookInput, sd: &SessionDir) {
    if input.event.as_deref() != Some("PostToolUse") || input.tool_name.as_deref() != Some("Bash") {
        return;
    }
    let Some(dir) = input.agent_id.as_deref().and_then(|a| agent_dir(sd, a)) else { return };
    let Some(id) = input.raw.get("tool_use_id").and_then(Value::as_str).filter(|id| name_ok(id)) else { return };
    #[cfg(unix)]
    unix::record_members(&dir.join(format!("{id}.pgid")));
    #[cfg(not(unix))]
    let _ = (dir, id);
}

/// D70 item 1: the `PreToolUse` output `out` of the guards with the rewrite of a subagent's `Bash` call
/// added. A call that a guard denies keeps `out`, with no record. On Windows the call is recorded and not rewritten.
/// A record that cannot be written gives `out` (the call runs as it is).
pub fn pre_tool(out: HookOutput, input: &HookInput, sd: &SessionDir, zygo: &Path) -> HookOutput {
    if denies(&out) {
        return out;
    }
    let Some((dir, name, original)) = background_call(input, sd) else { return out };
    let command = if cfg!(unix) { rewritten_command(zygo, &dir.join(format!("{name}.pgid")), original) } else { original.to_string() };
    let record = serde_json::json!({"command": command, "original": original});
    if write_private(&dir, &format!("{name}.json"), record.to_string().as_bytes()).is_err() {
        return out;
    }
    if !cfg!(unix) {
        return out;
    }
    let mut tin = input.tool_input.clone().unwrap_or(Value::Null);
    tin["command"] = Value::String(command);
    let reply = (input.agent.spec().hook_output)(&HookReply::Rewrite { input: &tin });
    if reply.is_null() {
        return out;
    }
    match out {
        HookOutput::Json(Value::Object(mut m)) => {
            add_missing(&mut m, reply);
            HookOutput::Json(Value::Object(m))
        }
        _ => HookOutput::Json(reply),
    }
}

/// Whether `out` refuses the tool call.
fn denies(out: &HookOutput) -> bool {
    matches!(out, HookOutput::Json(v) if v["hookSpecificOutput"]["permissionDecision"] == "deny")
}

/// Each key of `b` that `a` lacks, at any depth.
fn add_missing(a: &mut serde_json::Map<String, Value>, b: Value) {
    let Value::Object(b) = b else { return };
    for (k, v) in b {
        match (a.get_mut(&k), v) {
            (None, v) => {
                a.insert(k, v);
            }
            (Some(Value::Object(x)), v @ Value::Object(_)) => add_missing(x, v),
            _ => {}
        }
    }
}

/// `bytes` as the file `name` in `dir` (folder 0700, file 0600 on unix), written whole or not at all.
fn write_private(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)?;
    let tmp = dir.join(format!(".{name}.{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(&tmp)?, bytes)?;
    std::fs::rename(&tmp, dir.join(name))
}

/// One running background task of the subagent, as the block reason names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub description: String,
    pub command: String,
}

/// The records of `dir`: (command as it runs, original command).
fn records(dir: &Path) -> Vec<(String, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Some(v) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        if let (Some(c), Some(o)) = (v["command"].as_str(), v["original"].as_str()) {
            out.push((c.to_string(), o.to_string()));
        }
    }
    out
}

/// Whether Claude Code's `listed` command is the recorded `command`: equal, or the cut form `<first 1000
/// characters>… [+N chars]` of it.
fn same_command(listed: &str, command: &str) -> bool {
    if listed == command {
        return true;
    }
    match listed.rfind("\u{2026} [+") {
        Some(i) if listed.ends_with(" chars]") && i > 0 => command.starts_with(&listed[..i]),
        _ => false,
    }
}

/// The tasks of `background_tasks` that are this subagent's: a running or pending `shell` task whose command is one of
/// its records. The list of Claude Code 2.1.337 holds every task of the session (the lead's and the subagent itself
/// too), with no owner field, so the record is the owner.
pub fn own_tasks(input: &HookInput, dir: &Path) -> Vec<Task> {
    let Some(list) = input.raw.get("background_tasks").and_then(Value::as_array) else { return Vec::new() };
    let recs = records(dir);
    let mut out = Vec::new();
    for t in list {
        let text = |k: &str| t.get(k).and_then(Value::as_str).unwrap_or_default();
        if text("type") != "shell" || !matches!(text("status"), "running" | "pending") {
            continue;
        }
        let Some((_, original)) = recs.iter().find(|(c, _)| same_command(text("command"), c)) else { continue };
        out.push(Task { id: text("id").to_string(), description: text("description").to_string(), command: original.clone() });
    }
    out
}

/// D70 item 2: the block reason that names each task.
pub fn block_reason(tasks: &[Task]) -> String {
    let mut s = String::from("zygo: this subagent still has background tasks running:\n");
    for t in tasks {
        let mut c: String = t.command.trim().chars().take(SHOWN).collect();
        if t.command.trim().chars().count() > SHOWN {
            c.push('\u{2026}');
        }
        s.push_str(&format!("- {}: {} ({})\n", esc(&t.id), esc(&t.description), esc(&c)));
    }
    s.push_str(STOP_EACH);
    s
}

/// D70 items 2 and 3: `SubagentStop`. A first stop (`stop_hook_active` false) with a running shell task of this
/// subagent is blocked, and the records stay. Any other stop passes: on unix the recorded process groups that are still
/// alive and still this user's get SIGTERM, then SIGKILL after `grace` (also at a first stop with no task: a child that
/// a finished command left behind dies); the records are removed.
pub fn subagent_stop(input: &HookInput, sd: &SessionDir, grace: Duration) -> HookOutput {
    if input.event.as_deref() != Some("SubagentStop") {
        return HookOutput::None;
    }
    let Some(dir) = input.agent_id.as_deref().and_then(|a| agent_dir(sd, a)) else { return HookOutput::None };
    let active = input.raw.get("stop_hook_active").and_then(Value::as_bool).unwrap_or(false);
    if !active {
        let tasks = own_tasks(input, &dir);
        if !tasks.is_empty() {
            let reason = block_reason(&tasks);
            return HookOutput::Json((input.agent.spec().hook_output)(&HookReply::Block { reason: &reason, suppress_prompt: false }));
        }
    }
    #[cfg(unix)]
    reap(&dir, grace);
    #[cfg(not(unix))]
    let _ = grace;
    let _ = std::fs::remove_dir_all(&dir);
    HookOutput::None
}

#[cfg(unix)]
pub use self::unix::{mark, mark_group, parent_of, reap, start_matches_or_unknown, start_token, write_mark};

#[cfg(unix)]
mod unix {
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// How long the kill waits for the groups after SIGKILL.
    const AFTER_KILL: Duration = Duration::from_millis(500);
    /// The poll step of the waits.
    const STEP: Duration = Duration::from_millis(20);
    /// The most ancestors of the launcher that [`mark`] reads.
    const MAX_DEPTH: usize = 64;

    /// The start of the process `pid`, as a token that two processes with the same id do not share: the start time
    /// in clock ticks since boot from `/proc/<pid>/stat` (field 22), or else `ps -o lstart=`.
    pub fn start_token(pid: i32) -> Option<String> {
        proc_start(pid).or_else(|| ps(pid, "lstart="))
    }

    /// The start ticks of `pid` from `/proc/<pid>/stat`, when that file exists.
    fn proc_start(pid: i32) -> Option<String> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rest = &stat[stat.rfind(')')? + 1..];
        rest.split_whitespace().nth(19).map(str::to_string)
    }

    /// Whether the live process `pid` has the start that the record token `token` names: an all-digit token is the
    /// `/proc` form, any other token is the `ps -o lstart=` form (words with any run of spaces between them).
    pub fn start_matches(pid: i32, token: &str) -> bool {
        if token.bytes().all(|b| b.is_ascii_digit()) {
            return proc_start(pid).as_deref() == Some(token);
        }
        ps(pid, "lstart=").is_some_and(|now| now.split_whitespace().eq(token.split_whitespace()))
    }

    /// Like `start_matches`, but `None` when it cannot be told: `/proc` unreadable for a reason other than a missing
    /// process, or `ps` that cannot run or that fails with no "no such process" status. `Some(false)` is a process that
    /// is gone or has another start.
    pub fn start_matches_or_unknown(pid: i32, token: &str) -> Option<bool> {
        if token.bytes().all(|b| b.is_ascii_digit()) {
            return match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                Ok(_) => Some(proc_start(pid).as_deref() == Some(token)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
                Err(_) => None,
            };
        }
        let o = std::process::Command::new("ps").env("LC_ALL", "C").env("TZ", "UTC").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
        let now = String::from_utf8_lossy(&o.stdout).trim().to_string();
        match (o.status.success(), now.is_empty()) {
            (true, false) => Some(now.split_whitespace().eq(token.split_whitespace())),
            // `ps -p` exits 1 with no output for a process that does not exist.
            (false, true) if o.status.code() == Some(1) => Some(false),
            _ => None,
        }
    }

    /// The process group of `pid`: field 5 of `/proc/<pid>/stat`, or else `ps -o pgid=`.
    fn group_of(pid: i32) -> Option<i32> {
        if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            let rest = &stat[stat.rfind(')')? + 1..];
            return rest.split_whitespace().nth(2)?.parse().ok();
        }
        ps(pid, "pgid=")?.parse().ok()
    }

    /// The real user of the process `pid`: the owner of `/proc/<pid>`, or else `ps -o uid=`.
    fn uid_of(pid: i32) -> Option<u32> {
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(format!("/proc/{pid}")) {
            return Some(m.uid());
        }
        ps(pid, "uid=")?.parse().ok()
    }

    /// The parent of the process `pid`: field 4 of `/proc/<pid>/stat`, or else `ps -o ppid=`.
    pub fn parent_of(pid: i32) -> Option<i32> {
        if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            let rest = &stat[stat.rfind(')')? + 1..];
            return rest.split_whitespace().nth(1)?.parse().ok();
        }
        ps(pid, "ppid=")?.parse().ok()
    }

    fn ps(pid: i32, field: &str) -> Option<String> {
        // The mark shell and the hook must read the same text: the C locale and UTC.
        let o = std::process::Command::new("ps").env("LC_ALL", "C").env("TZ", "UTC").args(["-o", field, "-p", &pid.to_string()]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        (o.status.success() && !s.is_empty()).then_some(s)
    }

    /// The record of the process group `pg`: `<pg> <start token of its leader>`.
    pub fn write_mark(file: &Path, pg: i32) -> std::io::Result<()> {
        let token = start_token(pg).ok_or_else(|| std::io::Error::other("the group leader is gone"))?;
        let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else { return Err(std::io::Error::other("no folder")) };
        super::write_private(dir, &name.to_string_lossy(), format!("{pg} {token}\n").as_bytes())
    }

    /// `zygo bg-mark <file>`: the record of the process group of this process, when that group is safe to kill later.
    /// The group must lead its own session (Claude Code starts each `Bash` shell detached, so with `setsid`), and its
    /// leader must not be the zygo launcher of the session or an ancestor of it. Otherwise, and on any error, nothing
    /// is written; the command that follows the mark line runs either way.
    pub fn mark(file: &Path) {
        // SAFETY: plain calls with no pointers.
        let (pg, sid) = unsafe { (libc::getpgid(0), libc::getsid(0)) };
        if pg <= 1 || pg != sid {
            return;
        }
        mark_group(file, pg);
    }

    /// Whether `file` is `<x>/bg/<agent>/<u>.pgid` that [`mark_group`] may write: `<agent>` and `<u>` pass the name
    /// rule, no part is `..`, `<u>.json` exists in the folder (the record of the call), and `<u>.pgid` does not exist
    /// yet (not even as a link). The folder is never made. The session rule that lets the model run `zygo bg-mark`
    /// with no prompt (`mark_rule`) makes this the only guard on the path.
    fn mark_path_ok(file: &Path) -> bool {
        use std::path::Component;
        let (Some(dir), Some(name)) = (file.parent(), file.file_name().and_then(|n| n.to_str())) else { return false };
        let Some(u) = name.strip_suffix(".pgid") else { return false };
        let named = |p: Option<&Path>| p.and_then(Path::file_name).and_then(|n| n.to_str()).map(str::to_string);
        let ok = super::name_ok(u)
            && named(Some(dir)).is_some_and(|a| super::name_ok(&a))
            && named(dir.parent()).is_some_and(|b| b == super::DIR)
            && file.components().all(|c| c != Component::ParentDir);
        ok && dir.join(format!("{u}.json")).is_file() && std::fs::symlink_metadata(file).is_err()
    }

    /// The record of the group `pg` at `file`, when `file` passes [`mark_path_ok`] and `pg` is not the launcher's group
    /// or an ancestor's. Nothing is written otherwise.
    pub fn mark_group(file: &Path, pg: i32) {
        if !mark_path_ok(file) {
            return;
        }
        // `<session>/bg/<agent>/<u>.pgid`: the `pid` file of the session names the launcher.
        let launcher = file
            .ancestors()
            .nth(3)
            .and_then(|sd| std::fs::read_to_string(sd.join(zygo_core::session_dir::PID_FILE)).ok())
            .and_then(|t| t.trim().parse::<i32>().ok());
        let mut p = launcher;
        for _ in 0..MAX_DEPTH {
            match p {
                Some(x) if x == pg => return,
                Some(x) if x > 1 => p = parent_of(x),
                _ => break,
            }
        }
        let _ = write_mark(file, pg);
    }

    fn alive(pid: i32) -> bool {
        // SAFETY: plain integers; signal 0 sends nothing.
        unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
    }

    fn group_alive(pg: i32) -> bool {
        // SAFETY: as in `alive`.
        unsafe { libc::kill(-pg, 0) == 0 }
    }

    /// The seconds in a `ps -o etime=` text, `[[dd-]hh:]mm:ss`.
    fn etime_secs(text: &str) -> Option<u64> {
        let (days, rest) = match text.split_once('-') {
            Some((d, r)) => (d.parse::<u64>().ok()?, r),
            None => (0, text),
        };
        let mut secs = 0;
        let mut parts = 0;
        for part in rest.split(':') {
            secs = secs * 60 + part.parse::<u64>().ok()?;
            parts += 1;
        }
        (1..=3).contains(&parts).then_some(days * 86_400 + secs)
    }

    /// The tolerance of the start times: `etime` counts whole seconds, so a start time is up to one second late.
    const START_SLACK: Duration = Duration::from_secs(2);

    /// One `ps -A -o pgid=,etime=` snapshot for a `reap` pass, avoiding one `ps -A` spawn per dead-leader record.
    struct PsEtimeSnapshot {
        now: std::time::SystemTime,
        rows: Vec<(i32, Option<u64>)>,
    }

    impl PsEtimeSnapshot {
        fn capture() -> Option<Self> {
            let o = std::process::Command::new("ps").env("LC_ALL", "C").args(["-A", "-o", "pgid=,etime="]).output().ok()?;
            let now = std::time::SystemTime::now();
            if !o.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&o.stdout);
            let mut rows = Vec::new();
            for line in text.lines() {
                let mut f = line.split_whitespace();
                let (Some(g), Some(e)) = (f.next(), f.next()) else { continue };
                if let Ok(pg) = g.parse::<i32>() {
                    rows.push((pg, etime_secs(e)));
                }
            }
            (!rows.is_empty()).then_some(Self { now, rows })
        }

        fn member_older_than(&self, pg: i32, record: std::time::SystemTime) -> Option<bool> {
            let mut older = false;
            for &(g, age) in &self.rows {
                if g != pg {
                    continue;
                }
                let age = age?;
                let started = self.now.checked_sub(Duration::from_secs(age)).unwrap_or(std::time::UNIX_EPOCH);
                older |= started <= record + START_SLACK;
            }
            Some(older)
        }
    }

    /// The file of the members that [`record_members`] writes, beside the mark file `pgid_file`.
    fn members_path(pgid_file: &Path) -> std::path::PathBuf {
        pgid_file.with_extension("members")
    }

    /// The live processes of the group `pg`, from `ps -A -o pid=,pgid=`; empty when `ps` fails.
    fn live_members(pg: i32) -> Vec<i32> {
        let Ok(o) = std::process::Command::new("ps").env("LC_ALL", "C").args(["-A", "-o", "pid=,pgid="]).output() else { return Vec::new() };
        if !o.status.success() {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&o.stdout);
        let pairs = text.lines().filter_map(|l| {
            let mut f = l.split_whitespace();
            Some((f.next()?.parse::<i32>().ok()?, f.next()?.parse::<i32>().ok()?))
        });
        pairs.filter(|&(_, g)| g == pg).map(|(p, _)| p).collect()
    }

    /// The call end of the mark file `pgid_file`: `<pid> <start token>` for each live member of its group, in the file
    /// beside it, written whole or not at all. When the group is already gone, its finished foreground record
    /// (`<u>.pgid` and `<u>.json`) is pruned so exited calls do not accumulate.
    pub fn record_members(pgid_file: &Path) {
        let Some(pg) = std::fs::read_to_string(pgid_file).ok().and_then(|t| t.split_whitespace().next()?.parse::<i32>().ok()) else { return };
        if pg <= 1 {
            return;
        }
        if !group_alive(pg) {
            let _ = std::fs::remove_file(pgid_file);
            let _ = std::fs::remove_file(pgid_file.with_extension("json"));
            return;
        }
        let lines: String = live_members(pg).into_iter().filter_map(|p| Some(format!("{p} {}\n", start_token(p)?))).collect();
        let (Some(dir), Some(name)) = (pgid_file.parent(), members_path(pgid_file).file_name().map(|n| n.to_string_lossy().into_owned())) else {
            return;
        };
        if !lines.is_empty() {
            let _ = super::write_private(dir, &name, lines.as_bytes());
        }
    }

    /// Whether a member recorded in `file` still lives with its recorded start token, in the group `pg`. A line that
    /// does not read is skipped.
    fn recorded_member_lives(file: &Path, pg: i32) -> bool {
        let Ok(text) = std::fs::read_to_string(file) else { return false };
        text.lines().any(|l| {
            let Some((pid, token)) = l.trim().split_once(char::is_whitespace) else { return false };
            let (Ok(pid), token) = (pid.parse::<i32>(), token.trim()) else { return false };
            pid > 1 && !token.is_empty() && start_matches(pid, token) && group_of(pid) == Some(pg)
        })
    }

    /// Whether the group of the record `text` (the file `path`) may be killed: its leader is alive with the recorded
    /// start and this user's id; or its leader is gone, the user is not root, and a live member of the group started
    /// no later than the record (D9: the group id stays in use while any member lives, so such a member proves the
    /// group is the recorded one), or a member recorded at call end ([`record_members`]) lives with its start token in
    /// the group (D6 of backlog remediation 7). With no such member the record file is removed and nothing is killed.
    fn target(text: &str, path: &Path, snap: &mut Option<Option<PsEtimeSnapshot>>) -> Option<i32> {
        let (pg, token) = text.trim().split_once(char::is_whitespace)?;
        let pg: i32 = pg.parse().ok()?;
        let token = token.trim();
        if pg <= 1 || token.is_empty() {
            return None;
        }
        // SAFETY: plain calls.
        let (uid, euid) = unsafe { (libc::getuid(), libc::geteuid()) };
        if alive(pg) {
            return (start_matches(pg, token) && uid_of(pg) == Some(uid)).then_some(pg);
        }
        if euid == 0 || !group_alive(pg) {
            return None;
        }
        let record = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
        let older = snap.get_or_insert_with(PsEtimeSnapshot::capture).as_ref().and_then(|s| s.member_older_than(pg, record));
        match older {
            Some(true) => Some(pg),
            // D6 of backlog remediation 7: a member recorded at call end that lives with its start, in the group.
            Some(false) if recorded_member_lives(&members_path(path), pg) => Some(pg),
            Some(false) => {
                let _ = std::fs::remove_file(path);
                None
            }
            None => None,
        }
    }

    /// D70 item 3: SIGTERM to each recorded group of `dir` that [`target`] allows, then SIGKILL to each one still
    /// alive after `grace`. Bounded by `grace` plus [`AFTER_KILL`], plus at most one `ps -A` snapshot across all
    /// dead-leader records, plus, for each such record with a members file, one or
    /// two `ps` runs for each line of that file when `/proc` is missing ([`recorded_member_lives`]).
    pub fn reap(dir: &Path, grace: Duration) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut snap: Option<Option<PsEtimeSnapshot>> = None;
        let mut groups: Vec<i32> = rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "pgid"))
            .filter_map(|e| std::fs::read_to_string(e.path()).ok().and_then(|t| target(&t, &e.path(), &mut snap)))
            .collect();
        groups.sort_unstable();
        groups.dedup();
        for &pg in &groups {
            // SAFETY: plain integers; `pg` is a checked group id above 1.
            unsafe { libc::kill(-pg, libc::SIGTERM) };
        }
        let wait = |groups: &mut Vec<i32>, bound: Duration| {
            let end = Instant::now() + bound;
            loop {
                groups.retain(|&pg| group_alive(pg));
                if groups.is_empty() || Instant::now() >= end {
                    break;
                }
                std::thread::sleep(STEP);
            }
        };
        wait(&mut groups, grace);
        for &pg in &groups {
            // SAFETY: as above.
            unsafe { libc::kill(-pg, libc::SIGKILL) };
        }
        wait(&mut groups, AFTER_KILL);
    }
}
