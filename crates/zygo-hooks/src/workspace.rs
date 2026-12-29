//! The helpers of the core verbs and the member part of `session-start` (workspaces design W§9.1, W§9.2, W§9.4, W-C1
//! (C6); AU56, AU58, AU60, AU83, AU84, AU86, AU92, AU104). Owner: node H1 (decisions D1-D20 of
//! `docs/work/phase2/nodes/H1.md`).
//!
//! The helpers that the core verbs call are `check_folder`, `read_view`, `read_session_file`, `mark_busy`,
//! `verb_member`, `record_of`, `start_snapshot_child`, `snapshot_child`, `note`, `session_start` and
//! `session_start_with_sync` (the member part of `session-start`). The core has no dispatch of `zygo hook workspace`:
//! the `zygo` binary runs the plugin hook of `plugins/zygo-workspace` (`crates/zygo/src/cmd/hook.rs` `workspace_hook`),
//! and `plugins/zygo-workspace/tests/hook.rs` and `crates/zygo/tests/workspace_hook_plugin.rs` prove its rules. The
//! core dispatch (`run`, `run_with*`, the turn-wake trait and its tmux type, and the deny and block texts) was deleted
//! with the tests that drove only it (PH-23, node H7 of `docs/work/backlog-remediation-7`).
//!
//! Membership comes only from the session view marker in `ZYGO_SESSION_DIR`, never from `ZYGO_WORKSPACE` or
//! `ZYGO_PANE` (AU58, D2); `zygo hook prompt` reads `ZYGO_WORKSPACE` only as a gate before `mark_busy` looks for the
//! marker, as the OpenCode plugin does. The library reads no process environment: the session folder variable comes through `env`,
//! the state folder through `paths` and the zygo program through `zygo`. A hook never breaks the agent (C6): a failure
//! writes one line, to the session log for the session folder's files and to `errors.log` for the state folder's,
//! and the hook exits 0 (AU56, D14). The Claude Code `session-start` of a main loop member starts the rate-limited mail
//! sync child (mail sync design S§8.1, S§8.4, S-C1). Each lock wait here is at most 1 s (AU56, W§7.3). Nothing here ends
//! or removes a session, pane, member, turn or file (D19).

use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::mail::LazyMailPlugin;
use anyhow::{anyhow, bail};
use serde_json::Value;
use zygo_core::client::SessionText;
use zygo_core::esc;
use zygo_core::hook::{error_line, HookOutput, HookReply};
use zygo_core::paths::Paths;
use zygo_core::restore_record::RestoreStore;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{ResumeNote, SessionView};
use zygo_workspace::activity::{self, Activity};
use zygo_workspace::identity::{valid_pane_key, valid_ws_id};
use zygo_workspace::mail::{mail_dir, store};
use zygo_workspace::snapshot;
use zygo_workspace::state::{MemberRecord, MemberState, StateError, Store};

/// The `--event` values of `zygo hook workspace`.
pub const EVENTS: [&str; 11] =
    ["session", "prompt", "stop", "pre-tool", "tool-end", "session-end", "subagent-start", "subagent-stop", "message", "message-seen", "mail-wake"];

/// One hook call of a member: the CLI event name, the session folder, its view and the marker values that passed
/// their checks (AU84).
struct Ctx<'a> {
    event: &'a str,
    dir: &'a SessionDir,
    view: SessionView,
    ws_id: String,
    pane: String,
    store: Store,
    paths: &'a Paths,
}

/// The session folder of `ZYGO_SESSION_DIR` (D2): an absolute path whose last part is a folder and not a link. A
/// link above the last part is followed, as for the state folder (FIX-17).
pub fn check_folder(dir: &SessionDir) -> anyhow::Result<()> {
    let p = &dir.root;
    if !p.is_absolute() {
        bail!("ZYGO_SESSION_DIR is not an absolute path: {}", esc(&p.to_string_lossy()));
    }
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => bail!("{}: session folder is a link", p.display()),
        Ok(m) if !m.is_dir() => bail!("{}: session folder is not a folder", p.display()),
        Ok(_) => Ok(()),
        Err(e) => bail!("{}: {e}", p.display()),
    }
}

/// `true` when the failed open of `path` met a link: `ELOOP` from `O_NOFOLLOW`, or a link seen after the failure.
fn open_met_link(e: &std::io::Error, path: &Path) -> bool {
    #[cfg(unix)]
    if e.raw_os_error() == Some(libc::ELOOP) {
        return true;
    }
    #[cfg(not(unix))]
    let _ = e;
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// The member's session view (D2): no `view.json` gives `None`. The file is read by the rule of `read_session_file`.
pub fn read_view(dir: &SessionDir) -> anyhow::Result<Option<SessionView>> {
    let path = dir.view_json();
    let Some(bytes) = read_session_file(&path)? else { return Ok(None) };
    serde_json::from_slice(&bytes).map(Some).map_err(|e| anyhow!("{}: {e}", path.display()))
}

/// The bytes of a file of the session folder (D2; FIX-22): a missing file gives `None`. On unix the file is opened
/// with `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, so a link is refused and a FIFO does not make the reader wait; the
/// opened handle must be a regular file. The whole file is read; there is no size cap. Its callers: `read_view`
/// (`view.json`), and in `zygo::cmd::verbs` the setting verbs' `set_session` (its one read of the old `overrides.json`,
/// base spec §17.1) and `mirror` (its read of `overrides.json` for the member record, AU105).
pub fn read_session_file(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let mut f = match o.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if open_met_link(&e, path) => bail!("{}: is a link; not read", path.display()),
        Err(e) => bail!("{}: {e}", path.display()),
    };
    match f.metadata() {
        Ok(m) if m.is_file() => {}
        Ok(_) => bail!("{}: is not a regular file; not read", path.display()),
        Err(e) => bail!("{}: {e}", path.display()),
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    Ok(Some(bytes))
}

/// One session-log line `workspace hook <event>: <text>` (D14).
fn slog(dir: &SessionDir, event: &str, text: &str) {
    dir.append_log(&format!("workspace hook {event}: {text}"));
}

/// One `errors.log` line of the member's workspace, in the form of `slog` (D14).
fn elog(c: &Ctx, text: &str) {
    c.store.log_error(&format!("workspace hook {}: {text}", c.event));
}

/// The events of the core that write the line of a view that cannot be read, of a marker value that fails its check
/// (AU84, D6) or of a persistent `activity.json` condition (AU56; round 3, S2 and S4; see `change_within`). Only
/// `prompt` reaches them through `member` (`mark_busy`): one call per turn. The plugin keeps its own list of events.
const MARKER_LOG_EVENTS: [&str; 1] = ["prompt"];

/// The member context of `view` (D2, D6): `None` for a view with no marker. With `log`, a workspace id that fails its
/// check writes one session-log line, since it names no state folder (AU84), and a pane key that fails its check
/// writes one `errors.log` line in that workspace's state folder; without `log` they write nothing. Neither changes
/// anything else.
fn ctx_of<'a>(event: &'a str, dir: &'a SessionDir, view: SessionView, paths: &'a Paths, log: bool) -> Option<Ctx<'a>> {
    let m = view.workspace.as_ref()?.member.clone();
    if !valid_ws_id(&m.ws_id) {
        if log {
            slog(dir, event, &format!("invalid workspace id \"{}\" in the session view", esc(&m.ws_id)));
        }
        return None;
    }
    let store = Store::open(paths, &m.ws_id);
    if !valid_pane_key(&m.pane) {
        if log {
            store.log_error(&format!("workspace hook {event}: invalid pane key \"{}\" in the session view", esc(&m.pane)));
        }
        return None;
    }
    Some(Ctx { event, dir, view, ws_id: m.ws_id, pane: m.pane, store, paths })
}

/// The member context of the session folder `dir` for `mark_busy` (D2, D6): a refused folder is an error, which the
/// caller writes as one stderr line; a `view.json` that cannot be read gives `None` and, for the events of
/// `MARKER_LOG_EVENTS` only, writes one session-log line (the same flag as the marker checks of `ctx_of`).
fn member<'a>(event: &'a str, dir: &'a SessionDir, paths: &'a Paths) -> anyhow::Result<Option<Ctx<'a>>> {
    check_folder(dir)?;
    let log = MARKER_LOG_EVENTS.contains(&event);
    let view = match read_view(dir) {
        Ok(Some(v)) => v,
        Ok(None) => return Ok(None),
        Err(e) => {
            if log {
                slog(dir, event, &format!("{e:#}"));
            }
            return Ok(None);
        }
    };
    Ok(ctx_of(event, dir, view, paths, log))
}

/// One change of `activity.json` under `activity.lock` with the wait `bound` (AU56, D14). An `activity.json` that is a
/// link or not a regular file is not changed: `activity::update` refuses it with a `FileCondition` before it takes or
/// waits for the lock (FIX-22). A persistent condition of the files (the file is a link or is not a regular file, cannot
/// be read, is over the read limit, does not parse or is of a newer version; the lock file cannot be opened; the write
/// failed) writes one session-log line, only for the events of `MARKER_LOG_EVENTS` (the core calls it for `prompt`
/// only, through `mark_busy`). It returns the one-off failure (the lock not taken within `bound`, a refused over-limit result) to the caller.
fn change_within(c: &Ctx, bound: Duration, f: &mut dyn FnMut(&mut Activity)) -> anyhow::Result<()> {
    let persistent = |text: String| {
        if MARKER_LOG_EVENTS.contains(&c.event) {
            slog(c.dir, c.event, &text);
        }
    };
    match activity::update(c.dir, bound, f) {
        Err(e) if e.is::<activity::FileCondition>() => {
            persistent(format!("{e:#}"));
            Ok(())
        }
        r => r,
    }
}

/// The change of a main-loop `prompt` (W§9.1, AU43): a turn starts, `busy = true`, `tools_running = 0`.
fn start_turn(a: &mut Activity) {
    a.busy = true;
    a.tools_running = 0;
}

/// The busy mark of a member whose `/zygo:` verb panicked (W§9.1 `UserPromptSubmit` row; H1 attempt-2 review
/// round 4, T2). `zygo hook prompt` then lets the line reach the model (C6), while `workspace --event prompt` skipped
/// that line as consumed (`prompt::consumes`), so the prompt hook calls this when `ZYGO_WORKSPACE` is set. It is the
/// `prompt` change of the workspace hook (`start_turn`) through `member` and `change_within`; membership still comes only from
/// the view marker (AU58), and the AU86 block does not apply, since the line has already passed. It waits for
/// `activity.lock` at most `bound`, which the prompt hook gives as the smaller of `activity::LOCK_BOUND` and the time
/// left of its verb wait, so the hook keeps its 5 s bound (§17.1; round 4 follow-up F1); a zero `bound` tries the lock
/// once and does not wait. A persistent condition of the files writes the session-log line of the `prompt` event; a
/// one-off failure (the lock not taken within `bound`) is returned, so it goes into the one stderr line of C6. No or an
/// empty `ZYGO_SESSION_DIR` in `env`, no `view.json` or no marker: nothing. A refused session folder is an error (D2).
pub fn mark_busy(paths: &Paths, env: &dyn Fn(&str) -> Option<OsString>, bound: Duration) -> anyhow::Result<()> {
    let Some(sd) = env("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()) else { return Ok(()) };
    let dir = SessionDir::new(PathBuf::from(sd));
    match member("prompt", &dir, paths)? {
        Some(c) => change_within(&c, bound, &mut start_turn),
        None => Ok(()),
    }
}

/// The number of unread messages of the member (M§7, ML-2 `store::unread`), counted from the names in `new/` with no
/// message opened. A read error writes one stderr line and counts as 0, so no hook decision changes (M-C1, M§10, C6;
/// ML-10 D4). A member with `[features] mail` off (`view.mail`) has no mail tools: 0, and `mail/` is not read (M§7.1,
/// M§7.2, M§8; ML-10 review R1).
fn unread_mail(c: &Ctx) -> usize {
    unread_ids(c).len()
}

/// Intake staged peer mail before a member hook reads its inbox.
pub fn peer_preflight(event: &str, payload: &Value, dir: &SessionDir, paths: &Paths) {
    if !["prompt", "stop", "session", "message", "mail-wake"].contains(&event) || !main_loop(payload) {
        return;
    }
    if let Ok(Some(c)) = member(event, dir, paths) {
        peer_intake(&c);
    }
}

fn peer_intake(c: &Ctx) {
    if mail_enabled(c)
        && let Err(e) = zygo_workspace::mail::peer::intake(&c.store, Duration::from_secs(2))
    {
        c.store.log_error(&format!("workspace hook {}: peer intake: {e:#}", c.event));
    }
}

fn mail_enabled(c: &Ctx) -> bool {
    c.view.mail
}

/// The ids of the unread messages of the member, oldest first, by the rules of `unread_mail` (an error or mail off:
/// none).
fn unread_ids(c: &Ctx) -> Vec<String> {
    if !mail_enabled(c) {
        return Vec::new();
    }
    match store::unread_ids(&mail_dir(c.paths, &c.ws_id), &c.pane) {
        Ok(ids) => ids,
        Err(e) => {
            error_line(&format!("workspace hook {}: {e}", c.event));
            Vec::new()
        }
    }
}

/// The main loop: the input object has no `agent_id` key (W§9.1, the test of W§8.3; D5).
fn main_loop(p: &Value) -> bool {
    !p.as_object().is_some_and(|o| o.contains_key("agent_id"))
}

/// The id at `key` of a payload (an agent session id, C8, D9, or a subagent id, D7): a non-empty string; a missing
/// key, another type or `""` is no id.
fn payload_id<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Confirm a clear only for the live workspace member that owns this session.
pub(crate) fn handoff_context(payload: &Value, dir: &SessionDir, view: &SessionView, paths: &Paths) -> Option<String> {
    if view.agent != zygo_core::Agent::DEFAULT || !main_loop(payload) || payload.get("source").and_then(Value::as_str) != Some("clear") {
        return None;
    }
    let id = payload_id(payload, "session_id")?;
    let member = &view.workspace.as_ref()?.member;
    if member.direct || check_folder(dir).is_err() {
        return None;
    }
    let c = ctx_of("session-start", dir, view.clone(), paths, false)?;
    let ws = c.store.read().ok()??;
    let record = ws.members.get(&c.pane)?;
    if record.direct || c.store.live_session(record)?.canonicalize().ok()? != dir.root.canonicalize().ok()? {
        return None;
    }
    zygo_workspace::handoff::confirm(dir, id).ok().flatten()?;
    let path = zygo_core::handoff::confirmed_snapshot(dir, id).ok().flatten()?;
    Some(format!("Session handoff file: {}", path.display()))
}

/// The closure of `Store::update` found nothing to change: no write, no log line, no pending check (D8).
#[derive(Debug)]
struct Unchanged;

impl std::fmt::Display for Unchanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unchanged")
    }
}

impl std::error::Error for Unchanged {}

/// A state error of the member record: a state folder that is a link or not a folder gets its line in the session log,
/// since `errors.log` lives in that folder (D14); every other error gets one `errors.log` line.
fn log_state(c: &Ctx, e: &StateError) {
    match e {
        StateError::NotADirectory { .. } => slog(c.dir, c.event, &e.to_string()),
        _ => elog(c, &e.to_string()),
    }
}

/// The member record at a start, in one write (AU60, AU92, AU104, C8, W§7.4; D8, D9). No state writes nothing and
/// makes no folder. Commit: a `pending` that names this zygo session moves into the record (its own agent session id
/// when it has one), `first_started_at` is set from `pending.started_at` when it is absent or 0 and that time is not 0
/// (T§3.2), `note_pending` is cleared, and the values that `down` saved are cleared unless they were saved
/// for this zygo session (`saved_for`). A record of another zygo session is not changed. Record: a payload id that
/// differs from the stored one is written; no payload replaces a stored id with none. A record equal to the one read
/// is not written. After a write the `snapshot.pending` check runs, and a changed id starts the same snapshot child
/// (W§7.3, D15).
fn record_session(c: &Ctx, id: Option<&str>, zygo: &Path) {
    match c.store.read() {
        Ok(Some(_)) => {}
        Ok(None) => return,
        Err(e) => return log_state(c, &e),
    }
    let session = c.view.session.clone();
    let mut id_changed = false;
    let mut is_direct = false;
    let result = c.store.update(snapshot::HOOK_WAIT, &mut |w| {
        let Some(m) = w.members.get_mut(&c.pane) else {
            bail!("no member record for pane {}; not changed", c.pane);
        };
        is_direct = m.direct;
        let read = m.clone();
        let before = m.agent_session.clone();
        match m.pending.clone() {
            Some(p) if p.zygo_session == session => {
                if m.first_started_at.unwrap_or(0) == 0 && p.started_at != 0 {
                    m.first_started_at = Some(p.started_at);
                }
                m.zygo_session = Some(p.zygo_session);
                if let Some(a) = p.agent_session {
                    m.agent_session = Some(a);
                }
                m.state = MemberState::Running;
                m.pending = None;
                m.note_pending = false;
                // AU60: values saved for this zygo session (a `down --now` in its first turn) are kept.
                if m.saved_for.as_deref() != Some(session.as_str()) {
                    m.closed_units.clear();
                    m.interrupted.clear();
                    m.clean_stop = false;
                    m.saved_for = None;
                }
            }
            _ if !record_of(m, &session) => {
                bail!("member record of pane {} belongs to another session; not changed", c.pane);
            }
            _ => {}
        }
        if let Some(id) = id.filter(|id| m.agent_session.as_deref() != Some(*id)) {
            m.agent_session = Some(id.to_string());
        }
        if *m == read {
            return Err(Unchanged.into());
        }
        id_changed = m.agent_session != before;
        Ok(())
    });
    match result {
        Ok(_) => {}
        Err(StateError::Refused(e)) if e.is::<Unchanged>() => return,
        Err(e) => return log_state(c, &e),
    }
    // E§5.4: a direct member is on no pane, so its session commit starts no snapshot.
    if is_direct {
        return;
    }
    let want = id_changed.then_some(false);
    let taken = snapshot::take_pending(c.paths, &c.ws_id);
    if want.is_some() || taken.is_some() {
        start_snapshot(c, zygo, taken == Some(true));
    }
}

/// Check the observed checkout while the member and its session are locked.
pub(crate) fn confirm_checkout(
    dir: &SessionDir,
    view: &SessionView,
    paths: &Paths,
    id: &str,
    cwd: Option<&Path>,
    requested: bool,
    cleared: bool,
) -> anyhow::Result<()> {
    let Some(c) = ctx_of("session-start", dir, view.clone(), paths, false) else { return Ok(()) };
    // A normal launch can still show its session text when the workspace is unreadable.
    // A requested checkout must pass the locked validation below.
    if !requested && !matches!(c.store.read(), Ok(Some(state)) if !state.identities.is_empty() || !state.checkouts.is_empty()) {
        return Ok(());
    }
    let result = c.store.update_existing(snapshot::HOOK_WAIT, &mut |ws| {
        let Some(m) = ws.members.get(&c.pane) else { return Err(Unchanged.into()) };
        if m.direct
            && m.pending.is_none()
            && record_of(m, &view.session)
            && !cleared
            && let Some(current) = m.agent_session.as_deref()
            && current != id
            && ws.identities.iter().any(|i| i.kind == m.launch.kind && i.agent_session == current && i.key == c.pane)
        {
            bail!("callback conversation does not match the committed direct session; retry with the saved conversation");
        }
        let owned = match &m.pending {
            Some(p) => p.zygo_session == view.session && p.agent_session.as_deref().is_none_or(|s| s == id),
            None => record_of(m, &view.session) && m.agent_session.as_deref().is_none_or(|s| s == id),
        };
        if !owned {
            return Err(Unchanged.into());
        }
        let kind = m.launch.kind;
        let before = ws.checkouts.clone();
        zygo_workspace::selection::check_checkout(ws, kind, id, cwd, requested)?;
        if ws.checkouts == before {
            return Err(Unchanged.into());
        }
        Ok(())
    });
    match result {
        Err(StateError::Refused(e)) if e.is::<Unchanged>() => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_) => Ok(()),
    }
}

/// The agent session id of a direct session, from a `SessionStart` payload (restore design §4.1, D5): stored in the
/// restore record of `session` when that record has no id. A record with an id keeps it (OpenCode child sessions send
/// their own ids), except with `replace`: a Claude Code `SessionStart` with source `clear` starts a new conversation
/// under a new id, which replaces it. No record or no payload id changes nothing, and a store error writes one session-log line to `log_to` (C6: a hook never breaks the agent).
pub(crate) fn record_agent_session(paths: &Paths, session: &str, id: Option<&str>, replace: bool, log_to: Option<&SessionDir>) {
    let Some(id) = id else { return };
    let store = RestoreStore::at(paths);
    let res = if replace { store.set_agent_session(session, id) } else { store.set_agent_session_if_none(session, id) };
    if let (Err(e), Some(dir)) = (res, log_to) {
        slog(dir, "session-start", &format!("restore record: {e}"));
    }
}

/// Starts the snapshot child of the member `c` (W§7.3, D15); a failure writes one `errors.log` line.
fn start_snapshot(c: &Ctx, zygo: &Path, force: bool) {
    start_snapshot_child(c.paths, &c.ws_id, zygo, force, &|t| elog(c, t));
}

/// The member that a session verb mirrors to (AU105): the workspace id, the pane key and the zygo session of the
/// view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbMember {
    pub ws_id: String,
    pub pane: String,
    pub session: String,
}

/// A reader of process variables (`std::env::var_os` outside tests): the `ZYGO_WORKSPACE` gate of `verb_member`.
pub type EnvGate<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The marker of `dir` by the hook rule. With `gate` (the slash form, which runs in the prompt hook), `None` unless
/// `gate("ZYGO_WORKSPACE")` is set and not empty, before any read (the gate of `prompt::run_in_env`; W§18 #89). Then
/// `check_folder`, `read_view` and `ctx_of` with `log = false`: `None` (not a member) for a refused folder, a
/// `view.json` that is missing, a link, a FIFO, empty, not JSON or unreadable, no marker, or a workspace id or pane
/// key that fails AU84. It writes no line and no file.
pub fn verb_member(dir: &SessionDir, paths: &Paths, gate: Option<EnvGate<'_>>) -> Option<VerbMember> {
    if let Some(gate) = gate
        && !gate("ZYGO_WORKSPACE").is_some_and(|v| !v.is_empty())
    {
        return None;
    }
    check_folder(dir).ok()?;
    let view = read_view(dir).ok()??;
    let c = ctx_of("verb", dir, view, paths, false)?;
    Some(VerbMember { ws_id: c.ws_id, pane: c.pane, session: c.view.session })
}

/// `true` when `m` belongs to zygo session `session`: its `pending` names it, or its `zygo_session` is it.
pub fn record_of(m: &MemberRecord, session: &str) -> bool {
    m.pending.as_ref().is_some_and(|p| p.zygo_session == session) || m.zygo_session.as_deref() == Some(session)
}

/// Starts `<zygo> ws snapshot --ws-id <ws_id> [--force]` as a detached child and does not wait for it (W§7.3, D15):
/// stdin, stdout and stderr to `/dev/null`, on unix in `/` and in a new session (`setsid`). A child that cannot start
/// queues the flag again and gives one line to `log`.
// The caller does not wait for the child: it ends soon after, and `init` reaps the child (W§7.3: the hook does not
// wait for the 2 s check of AU89).
#[allow(clippy::zombie_processes)]
pub fn start_snapshot_child(paths: &Paths, ws_id: &str, zygo: &Path, force: bool, log: &dyn Fn(&str)) {
    let mut cmd = Command::new(zygo);
    cmd.args(["ws", "snapshot", "--ws-id", ws_id]);
    if force {
        cmd.arg("--force");
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.current_dir("/");
        // SAFETY: the closure runs in the child between fork and exec and calls only `setsid`, which is
        // async-signal-safe; it allocates nothing.
        unsafe {
            cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
    }
    if let Err(e) = cmd.spawn() {
        match snapshot::queue_pending(paths, ws_id, force) {
            Ok(()) => log(&format!("cannot start the snapshot: {e}; snapshot.pending set again")),
            Err(q) => log(&format!("cannot start the snapshot: {e}; snapshot.pending not set: {q:#}")),
        }
    }
}

/// Runs the body of `zygo ws snapshot` (M1, C10; D15). An `Err` or a panic of `body` queues `snapshot.pending`
/// again with `force`, so the next trigger takes the snapshot, and gives `Err` with the body's text (a panic:
/// `the snapshot panicked: <message>`), followed by `; snapshot.pending not set: <error>` when the queue fails.
pub fn snapshot_child(paths: &Paths, ws_id: &str, force: bool, body: &mut dyn FnMut() -> anyhow::Result<()>) -> anyhow::Result<()> {
    let text = match panic::catch_unwind(AssertUnwindSafe(&mut *body)) {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(e)) => format!("{e:#}"),
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_string());
            format!("the snapshot panicked: {msg}")
        }
    };
    match snapshot::queue_pending(paths, ws_id, force) {
        Ok(()) => Err(anyhow!("{text}")),
        Err(q) => Err(anyhow!("{text}; snapshot.pending not set: {q:#}")),
    }
}

/// The resume note of W§9.4 (AU42, AU72; D11): with `clean_stop = false` only the crash sentence; else the
/// interrupted line and the units line, each when its list is not empty, joined by `\n`; `None` when there is nothing
/// to say. Each type, id and unit is escaped; an empty type prints the id alone.
pub fn note(n: &ResumeNote) -> Option<String> {
    if !n.clean_stop {
        return Some("zygo did not stop this session cleanly; the list of closed units was not saved.".to_string());
    }
    let mut lines = Vec::new();
    if !n.interrupted.is_empty() {
        let items: Vec<String> = n
            .interrupted
            .iter()
            .map(|s| if s.agent_type.is_empty() { esc(&s.agent_id) } else { format!("{} {}", esc(&s.agent_type), esc(&s.agent_id)) })
            .collect();
        lines.push(format!(
            "zygo stopped this session while subagents {} were running; their results were lost; dispatch them again if still needed.",
            items.join(", ")
        ));
    }
    if !n.closed_units.is_empty() {
        let units: Vec<String> = n.closed_units.iter().map(|u| esc(u)).collect();
        lines.push(format!(
            "Units {} were closed when zygo stopped this session; call work_begin to open them again if work continues.",
            units.join(", ")
        ));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Removes the resume note inputs from the session view (W§9.4, AU60; D11); a failure writes one session-log line.
fn clear_note(c: &Ctx) {
    let cleared = || -> anyhow::Result<()> {
        let Some(mut v) = read_view(c.dir)? else { return Ok(()) };
        match v.workspace.as_mut() {
            Some(w) if w.resume_note.is_some() => w.resume_note = None,
            _ => return Ok(()),
        }
        v.save(c.dir)
    };
    if let Err(e) = cleared() {
        slog(c.dir, c.event, &format!("{e:#}"));
    }
}

/// The member part of `SessionStart` (W§9.1, W§9.4, AU60, AU92, AU104; D11) for the main loop of a member view;
/// `text` is the session text. The output is the session text, an empty line, item 8 when `view.mail` is on (with the
/// S§10.4 clause when sync is on and the member cache is not empty), the
/// state reads and holds a record for the pane, then the note, then, for Claude Code only, the mail delivery line
/// when `view.mail` is on and `new/` holds mail (M§7.2); empty parts are left out. OpenCode gets the delivery line in
/// the user turn through the `message` event, so its per-request text does not change with the unread count and
/// stays in the cached prefix (base design §10.4, session text design T§11; FX-33). The OpenCode note is shown only
/// while its inputs are not bound to an agent session or are bound to the payload `input.sessionID` (W§9.4, AU72,
/// AU104; FX-33): until the plugin's `session` call removes inputs of another session (D10), they are not shown to
/// this one, and a payload with no id shows bound inputs to no session. Claude Code: the whole hook
/// output is written to `out` and flushed first (a write error returns `Err` with nothing written to any file), then
/// the member record is written (D8, D9), then the note inputs are removed from the view when it held them; the result
/// is `None`; for the main loop the mail sync child then starts by the gap, and a child that does not start changes no
/// output (S§8.1 row 2, S§8.4, S-C1). OpenCode adds the session text to every model request, so the result is
/// `Some(output)` and nothing is written but the item 8 store: the plugin's `session` call owns the record, the note
/// rule (D10) and the sync start. For OpenCode with a payload `input.sessionID`, item 8 comes from
/// `session_start::fixed_item`: built at the first request of that session id and reused as it is by its later
/// requests (M§8a item 1, FX-9); a payload with no id builds it at each request.
pub fn session_start(
    payload: &Value,
    dir: &SessionDir,
    view: &SessionView,
    paths: &Paths,
    zygo: &Path,
    out: &mut dyn Write,
    text: &str,
) -> anyhow::Result<Option<String>> {
    session_start_with_sync(payload, dir, view, paths, zygo, out, text, None, None)
}

/// `session_start` with the seams of the plugin `zygo-mail` (S-C9, D49): `exec` takes its program starts (the sync
/// child) and `clock` its clock; `None` is production.
#[allow(clippy::too_many_arguments)]
pub fn session_start_with_sync(
    payload: &Value,
    dir: &SessionDir,
    view: &SessionView,
    paths: &Paths,
    zygo: &Path,
    out: &mut dyn Write,
    text: &str,
    exec: Option<zygo_plugin_host::ExecFn>,
    clock: Option<zygo_plugin_host::Clock>,
) -> anyhow::Result<Option<String>> {
    if view.agent.spec().session_text == SessionText::Unavailable {
        return Ok(None);
    }
    // The OpenCode call runs per model request: a marker that fails its check writes no line there (D6).
    let log = match view.agent.spec().session_text {
        SessionText::StartHook => true,
        SessionText::PerRequest | SessionText::Unavailable => false,
    };
    let Some(c) = ctx_of("session-start", dir, view.clone(), paths, log) else { return Ok(Some(text.to_string())) };
    if main_loop(payload) && matches!(view.agent.spec().session_text, SessionText::StartHook) {
        peer_intake(&c);
    }
    let inputs = view.workspace.as_ref().and_then(|w| w.resume_note.as_ref());
    // M§8a item 1: item 8 after the mechanics text, before the resume note, from `workspace.json` read at this start,
    // with the S§10.4 clause when sync is on and the member cache is not empty.
    // A read error or no state gives no item and no line of its own (record_session's read writes the one line, C6).
    let mut mail = LazyMailPlugin::new(dir, paths, zygo, exec, clock);
    let mut built = || {
        c.store.read().ok().flatten().and_then(|ws| {
            let remote = mail.get().map(|p| p.remote(&c.ws_id)).unwrap_or_default();
            let (peers, incoming) = zygo_workspace::mail::peer::discovery(paths, &c.ws_id, Duration::from_secs(2)).unwrap_or_default();
            crate::mail::session_item_with_peers(&ws, &c.pane, view.agent, &remote, &peers, incoming)
        })
    };
    // FX-9: OpenCode calls this per model request; the main-loop SessionStart of M§8a item 1 is the first request of
    // an OpenCode session id, and later requests of that id reuse its stored item 8.
    let mode = view.agent.spec().session_text;
    let item = match (view.mail, mode, payload.pointer("/input/sessionID").and_then(Value::as_str)) {
        (false, ..) => None,
        // A store that cannot be used builds item 8 and writes no line (D6).
        (true, SessionText::PerRequest, Some(id)) => crate::session_start::fixed_item(dir, id, &mut built),
        (true, ..) => built(),
    };
    // M§7.2, ML-10 D5: the Claude Code mail delivery line comes after the resume note while `new/` holds mail. OpenCode
    // gets it from the `message` event and does not read `mail/` here (FX-33).
    let line = match mode {
        SessionText::StartHook => match unread_mail(&c) {
            0 => None,
            n => Some(crate::mail::delivery_line(n)),
        },
        SessionText::PerRequest | SessionText::Unavailable => None,
    };
    // W§9.4, AU104 (FX-33): OpenCode shows the note only to the agent session its inputs are bound to.
    let shown = inputs.filter(|n| match mode {
        SessionText::StartHook => true,
        SessionText::Unavailable => false,
        SessionText::PerRequest => match n.agent_session.as_deref() {
            None => true,
            Some(owner) => payload.pointer("/input/sessionID").and_then(Value::as_str) == Some(owner),
        },
    });
    let handoff = handoff_context(payload, dir, view, paths);
    let output = [Some(text.to_string()), item, shown.and_then(note), line, handoff]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    match view.agent.spec().session_text {
        SessionText::StartHook => {
            let rendered =
                HookOutput::Json((view.agent.spec().hook_output)(&HookReply::Context { event: "SessionStart", text: &output })).to_stdout();
            out.write_all(rendered.as_bytes())?;
            out.flush()?;
            record_session(&c, payload_id(payload, "session_id"), zygo);
            if inputs.is_some() {
                clear_note(&c);
            }
            // S§8.1 row 2, S§10.2 item 2: this is the member `session` event of Claude Code (W§9.1); the main loop
            // starts the sync child by the gap, after the output is written (S-C1).
            if main_loop(payload)
                && let Some(p) = mail.get()
            {
                p.start(&c.ws_id);
            }
            Ok(None)
        }
        SessionText::PerRequest => Ok(Some(output)),
        SessionText::Unavailable => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_core::restore_record::RestoreRecord;
    use zygo_core::Agent;

    const SID: &str = "01SESSION";

    fn paths(p: &Path) -> Paths {
        Paths {
            config_file: p.join("config.toml"),
            cache_dir: p.join("cache"),
            data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"),
            marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"),
            approvals_file: p.join("data/approvals.toml"),
            usage_db: p.join("data/usage.db"),
        }
    }

    fn rec(agent_session: Option<&str>) -> RestoreRecord {
        RestoreRecord {
            zygo_session: SID.into(),
            agent: "claude".into(),
            agent_session: agent_session.map(Into::into),
            account: None,
            profile: None,
            folder: "/work/x".into(),
            branch: None,
            args: vec![],
            launcher_pid: 1,
            launcher_token: None,
            started: 1,
            ending: None,
            written: 0,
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

    /// Runs `session_start::run_member` for a direct session (a view with no workspace): `agent` gets `bytes` as its
    /// hook payload, with `event` as the `--event` flag.
    fn start(t: &tempfile::TempDir, agent: &str, event: Option<&str>, bytes: &str) {
        start_in(t, agent, event, bytes, None);
    }

    /// `start` with the workspace part of the view: `Some(direct)` is a member, direct or on a pane.
    fn start_in(t: &tempfile::TempDir, agent: &str, event: Option<&str>, bytes: &str, member: Option<bool>) {
        let paths = paths(t.path());
        let dir = SessionDir::new(paths.sessions_dir.join(SID));
        dir.create().unwrap();
        let agent = agent.parse::<Agent>().unwrap();
        let workspace = member.map(|direct| zygo_core::session_view::ViewWorkspace {
            member: zygo_core::session_view::Member { ws_id: "0123456789abcdef".into(), pane: "kaaaaaaaa".into(), direct, ..Default::default() },
            resume_note: None,
            extra: Default::default(),
        });
        let view = SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace, ..Default::default() };
        view.save(&dir).unwrap();
        let mut input = zygo_core::hook::HookInput::parse(agent, bytes.as_bytes()).unwrap();
        input.cli_event = event.map(Into::into);
        crate::session_start::run_member(&input, &dir, &paths, Path::new("/missing"), &mut Vec::new()).unwrap();
    }

    const OC: &str = r#"{"input":{"sessionID":"ses_1","agent":"build","model":{"providerID":"zygo","id":"lead"}},"output":{}}"#;

    fn stored(t: &tempfile::TempDir) -> Vec<Option<String>> {
        RestoreStore::at(&paths(t.path())).list().into_iter().map(|r| r.agent_session).collect()
    }

    #[test]
    fn restore_record_claude_session_start_sets_the_id_of_an_open_record() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start(&t, "claude-code", None, r#"{"session_id":"abc"}"#);
        assert_eq!(stored(&t), vec![Some("abc".to_string())]);
    }

    #[test]
    fn restore_record_opencode_session_start_sets_the_id_from_input_session_id() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start(&t, "opencode", None, OC);
        assert_eq!(stored(&t), vec![Some("ses_1".to_string())]);
    }

    #[test]
    fn restore_record_session_start_keeps_an_existing_id() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start(&t, "opencode", None, OC);
        start(&t, "opencode", None, &OC.replace("ses_1", "ses_2"));
        assert_eq!(stored(&t), vec![Some("ses_1".to_string())]);
    }

    #[test]
    fn restore_record_a_direct_member_records_the_id_and_a_pane_member_does_not() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start_in(&t, "opencode", None, OC, Some(false));
        assert_eq!(stored(&t), vec![None], "a pane member records nothing (D10)");
        start_in(&t, "opencode", None, OC, Some(true));
        assert_eq!(stored(&t), vec![Some("ses_1".to_string())]);
    }

    #[test]
    fn restore_record_a_claude_clear_replaces_the_id_and_other_sources_keep_it() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start(&t, "claude-code", None, r#"{"session_id":"a","source":"startup"}"#);
        for source in ["resume", "startup", "compact"] {
            start(&t, "claude-code", None, &format!(r#"{{"session_id":"b","source":"{source}"}}"#));
            assert_eq!(stored(&t), vec![Some("a".to_string())], "{source}");
        }
        start(&t, "claude-code", None, r#"{"session_id":"b","source":"clear"}"#);
        assert_eq!(stored(&t), vec![Some("b".to_string())]);
        start(&t, "opencode", None, &OC.replace("ses_1", "ses_9").replace(r#""output""#, r#""source":"clear","output""#));
        assert_eq!(stored(&t), vec![Some("b".to_string())], "OpenCode never replaces");
    }

    #[test]
    fn restore_record_subagent_event_writes_no_id() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        start(&t, "opencode", Some("subagent"), OC);
        assert_eq!(stored(&t), vec![None]);
    }

    #[test]
    fn restore_record_session_start_with_no_record_writes_none() {
        let t = tempfile::tempdir().unwrap();
        start(&t, "claude-code", None, r#"{"session_id":"abc"}"#);
        assert!(stored(&t).is_empty());
        assert!(!t.path().join("data/state/restore").exists());
    }

    #[test]
    fn restore_record_session_start_without_a_payload_id_changes_nothing() {
        let t = tempfile::tempdir().unwrap();
        RestoreStore::at(&paths(t.path())).write(&rec(None)).unwrap();
        for (agent, bytes) in [
            ("claude-code", r#"{"session_id":""}"#),
            ("claude-code", r#"{"session_id":7}"#),
            ("claude-code", "{}"),
            ("opencode", r#"{"input":{"sessionID":""},"output":{}}"#),
            ("opencode", r#"{"input":{"sessionID":5},"output":{}}"#),
        ] {
            start(&t, agent, None, bytes);
        }
        assert_eq!(stored(&t), vec![None]);
    }
}
