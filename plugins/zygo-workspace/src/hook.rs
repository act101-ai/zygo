//! The hook `workspace` (`zygo hook workspace --event <event>`; workspaces design W§9.1, W§9.2, W§9.4, W-C1 (C6);
//! AU56, AU58, AU60, AU83, AU84, AU86, AU92, AU104; PH-23): the workspace hook that production runs. The core has no
//! copy of it: `crates/zygo-hooks/src/workspace.rs` keeps only the helpers of the core verbs and the member part of
//! `session-start`.
//!
//! The core keeps three parts of the call (`crates/zygo/src/cmd/hook.rs` `workspace_hook`): the required `--event`,
//! the `/zygo:` consume rule of a `prompt` line (`prompt::consumes`: the dispatcher is the core's), and the reply form
//! of [`Reply`]. Membership comes only from the session view marker in `ZYGO_SESSION_DIR` (AU58, D2). A hook never
//! breaks the agent (C6): a failure writes one line, to the session log for the session folder's files and to
//! `errors.log` for the state folder's (AU56, D14). Each lock wait is at most 1 s, and so is the proxy status read of
//! the mail wake (AU56, W§7.3, M§7.3 "Waits"). The children `zygo ws snapshot` and `zygo mail sync` start detached
//! (`spawn.start` in the component). Nothing here ends or removes a session, pane, member, turn or file (D19).

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use serde::Deserialize;
use serde_json::Value;

use crate::activity::{self, Activity};
use crate::identity::{valid_pane_key, valid_ws_id};
use crate::mail::wake::{self as mail_wake, Defer, Outcome, Probe, Ready, TmuxDefer};
use crate::mail::{mail_dir, store};
use crate::mux::{self, Multiplexer};
use crate::snapshot;
use crate::state::{MemberRecord, MemberState, Phase, StateError, Store, Workspace};
use crate::zc::{Config, MailConfig};
use crate::zcore::client::{SessionText, TurnEnd};
use crate::zcore::esc;
use crate::zcore::hook::HookReply;
use crate::zcore::paths::Paths;
use crate::zcore::session_dir::SessionDir;
use crate::zcore::Agent;

/// The `--event` values of `zygo hook workspace`.
pub const EVENTS: [&str; 11] =
    ["session", "prompt", "stop", "pre-tool", "tool-end", "session-end", "subagent-start", "subagent-stop", "message", "message-seen", "mail-wake"];

/// The deny reason of an `Agent` call while `down` drains (W§9.2).
pub const DRAINING: &str = "zygo: workspace is draining for down; finish your turn";
/// The deny reason of an `Agent` call and the block reason of a prompt while `down` stops the workspace (W§9.2).
pub const STOPPING: &str = "zygo: workspace is stopping";

/// The reply of one hook call to the core (`on-hook`): `None`, no output; `Some(text)`, the hook's stdout (a JSON
/// object of the client contract, or for the `message` event the plain delivery line, FX-33); an error is one text
/// that starts with a line feed, which the core writes as the one stderr line of C6.
pub fn reply(out: anyhow::Result<Option<String>>) -> Option<String> {
    match out {
        Ok(o) => o,
        Err(e) => Some(format!("\n{e:#}")),
    }
}

/// The fields of `view.json` that the hook reads. The fields that the core's `SessionView` requires are required
/// here too, so a view that the core could not read is not read here (D2); every other field is not read and is kept
/// by a change ([`bind_note`] changes the JSON object).
#[derive(Debug, Clone, Deserialize)]
struct View {
    session: String,
    agent: Agent,
    #[serde(default)]
    mail: bool,
    #[serde(default)]
    workspace: Option<ViewWorkspace>,
    #[allow(dead_code)]
    main_role: serde::de::IgnoredAny,
    #[allow(dead_code)]
    legend: serde::de::IgnoredAny,
    #[allow(dead_code)]
    disabled_roles: serde::de::IgnoredAny,
    #[allow(dead_code)]
    work_units: serde::de::IgnoredAny,
    #[allow(dead_code)]
    results: serde::de::IgnoredAny,
    #[allow(dead_code)]
    navigation: serde::de::IgnoredAny,
}

#[derive(Debug, Clone, Deserialize)]
struct ViewWorkspace {
    member: ViewMember,
}

#[derive(Debug, Clone, Deserialize)]
struct ViewMember {
    ws_id: String,
    pane: String,
}

/// One hook call of a member: the CLI event name, the session folder, its view and the marker values that passed
/// their checks (AU84).
struct Ctx<'a> {
    event: &'a str,
    dir: &'a SessionDir,
    view: View,
    ws_id: String,
    pane: String,
    store: Store,
    paths: &'a Paths,
    config: &'a dyn Fn() -> Result<Config, String>,
    /// The first mail read error of the call: the reply of the call is that error (M-C1, C6).
    mail_error: std::cell::RefCell<Option<String>>,
}

/// The session folder of `ZYGO_SESSION_DIR` (D2): an absolute path whose last part is a folder and not a link.
fn check_folder(dir: &SessionDir) -> anyhow::Result<()> {
    let p = &dir.root;
    if !p.is_absolute() {
        bail!("ZYGO_SESSION_DIR is not an absolute path: {}", esc(&p.to_string_lossy()));
    }
    // In the component the session folder is a preopened root, which WASI shows as a folder whatever its path is:
    // `probe.stat` with no link followed gives the host's fact.
    #[cfg(target_arch = "wasm32")]
    {
        use crate::bindings::zygo::host1_1_0::probe;
        match probe::stat(&p.to_string_lossy(), false).map(|m| m.kind) {
            Some(probe::Kind::Link) => bail!("{}: session folder is a link", p.display()),
            Some(probe::Kind::Dir) => Ok(()),
            Some(_) => bail!("{}: session folder is not a folder", p.display()),
            None => bail!("{}: {}", p.display(), std::io::Error::from(std::io::ErrorKind::NotFound)),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    match fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => bail!("{}: session folder is a link", p.display()),
        Ok(m) if !m.is_dir() => bail!("{}: session folder is not a folder", p.display()),
        Ok(_) => Ok(()),
        Err(e) => bail!("{}: {e}", p.display()),
    }
}

/// The member's session view (D2): no `view.json` gives `None`.
fn read_view(dir: &SessionDir) -> anyhow::Result<Option<View>> {
    let path = dir.view_json();
    let Some(bytes) = crate::own::read(dir, "view.json")? else { return Ok(None) };
    serde_json::from_slice(&bytes).map(Some).map_err(|e| anyhow!("{}: {e}", path.display()))
}

/// The bytes of a file of the session folder (D2; FIX-22): a missing file gives `None`; a link or a file that is not
/// a regular file is refused. On unix the open is `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`; WASI has neither flag, so in
/// the component the metadata is checked before the open (the race that remains is inside the session folder).
pub(crate) fn read_session_file(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.file_type().is_symlink() => bail!("{}: is a link; not read", path.display()),
        Ok(m) if !m.is_file() => bail!("{}: is not a regular file; not read", path.display()),
        _ => {}
    }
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

/// The events that write the line of a view that cannot be read, of a marker value that fails its check (AU84, D6)
/// or of a persistent `activity.json` condition (AU56).
const MARKER_LOG_EVENTS: [&str; 3] = ["prompt", "session", "session-end"];

/// The member context of `view` (D2, D6): `None` for a view with no marker; with `log`, a marker value that fails its
/// check writes one line.
fn ctx_of<'a>(
    event: &'a str,
    dir: &'a SessionDir,
    view: View,
    paths: &'a Paths,
    config: &'a dyn Fn() -> Result<Config, String>,
    log: bool,
) -> Option<Ctx<'a>> {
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
    Some(Ctx { event, dir, view, ws_id: m.ws_id, pane: m.pane, store, paths, config, mail_error: std::cell::RefCell::new(None) })
}

/// The member context of the session folder `dir` (D2, D6): a refused folder is an error; a `view.json` that cannot
/// be read gives `None` and, for the events of `MARKER_LOG_EVENTS` only, one session-log line.
fn member<'a>(
    event: &'a str,
    dir: &'a SessionDir,
    paths: &'a Paths,
    config: &'a dyn Fn() -> Result<Config, String>,
) -> anyhow::Result<Option<Ctx<'a>>> {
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
    Ok(ctx_of(event, dir, view, paths, config, log))
}

/// One change of `activity.json` under `activity.lock` with the hook bound (AU56, D14), by the line rule of the core.
fn change(c: &Ctx, f: &mut dyn FnMut(&mut Activity)) {
    let persistent = |text: String| {
        if MARKER_LOG_EVENTS.contains(&c.event) {
            slog(c.dir, c.event, &text);
        }
    };
    match activity::update(c.dir, mail_wake::bound(activity::LOCK_BOUND), f) {
        Err(e) if e.is::<activity::FileCondition>() => persistent(format!("{e:#}")),
        Err(e) => slog(c.dir, c.event, &format!("{e:#}")),
        Ok(()) => {}
    }
}

/// The change of a main-loop `prompt` (W§9.1, AU43): a turn starts, `busy = true`, `tools_running = 0`.
fn start_turn(a: &mut Activity) {
    a.busy = true;
    a.tools_running = 0;
}

/// The number of unread messages of the member (M§7, ML-2).
fn unread_mail(c: &Ctx) -> usize {
    unread_ids(c).len()
}

/// The ids of the unread messages of the member, oldest first; a read error counts as none, writes one session-log line
/// and becomes the error reply of the call, which the core writes as the one stderr line (M-C1, C6); mail off: none,
/// and `mail/` is not read.
fn unread_ids(c: &Ctx) -> Vec<String> {
    if !c.view.mail {
        return Vec::new();
    }
    match store::unread_ids(&mail_dir(c.paths, &c.ws_id), &c.pane) {
        Ok(ids) => ids,
        Err(e) => {
            slog(c.dir, c.event, &e.to_string());
            c.mail_error.borrow_mut().get_or_insert_with(|| e.to_string());
            Vec::new()
        }
    }
}

/// The ids of the unread messages that this launch announced to the OpenCode member (M§7.2, M§7.3; FX-33 F1).
const MAIL_SEEN: &str = "mail-seen.json";

/// The ids that the last `message` line named, until the plugin's `message-seen` call (M§7.2; FX-35).
const MAIL_OFFERED: &str = "mail-offered.json";

fn id_file(c: &Ctx, name: &str) -> Vec<String> {
    match crate::own::read(c.dir, name) {
        Ok(Some(b)) => serde_json::from_slice(&b).unwrap_or_default(),
        Ok(None) => Vec::new(),
        Err(e) => {
            slog(c.dir, c.event, &format!("{e:#}"));
            Vec::new()
        }
    }
}

fn set_id_file(c: &Ctx, name: &str, ids: &[String]) {
    let written = serde_json::to_vec(ids).map_err(anyhow::Error::from).and_then(|b| crate::own::write(c.dir, name, &b));
    if let Err(e) = written {
        slog(c.dir, c.event, &format!("{name} not written: {e:#}"));
    }
}

fn mail_seen(c: &Ctx) -> Vec<String> {
    id_file(c, MAIL_SEEN)
}

fn set_mail_seen(c: &Ctx, ids: &[String]) {
    set_id_file(c, MAIL_SEEN, ids);
}

/// The plugin's `message-seen` call (M§7.2; FX-35): `MAIL_SEEN` := (announced ∪ offered) ∩ `new/`; `MAIL_OFFERED` is
/// removed.
fn ack_offered(c: &Ctx) {
    if !crate::own::is_file(&c.dir.root.join(MAIL_OFFERED)) {
        return;
    }
    let offered = id_file(c, MAIL_OFFERED);
    let mut seen = mail_seen(c);
    seen.extend(offered);
    let ids: Vec<String> = unread_ids(c).into_iter().filter(|i| seen.contains(i)).collect();
    set_mail_seen(c, &ids);
    if let Err(e) = crate::own::remove(c.dir, MAIL_OFFERED) {
        slog(c.dir, c.event, &format!("{MAIL_OFFERED} not removed: {e}"));
    }
}

/// True when `id` is the OpenCode main session recorded for the member (AU104).
fn main_session(c: &Ctx, id: Option<&str>) -> bool {
    let Some(id) = id else { return false };
    matches!(c.store.read(), Ok(Some(ws)) if ws.members.get(&c.pane).and_then(|m| m.agent_session.as_deref()) == Some(id))
}

/// True in phase `draining`, `stopping` or `down` (M§9; FX-35 F3).
fn wake_stopped(c: &Ctx) -> bool {
    matches!(c.store.phase_unlocked(), Some(Phase::Draining | Phase::Stopping | Phase::Down))
}

/// Try `try_no` of the wake of the member's own pane (M§7.3), with the `[mail]` config of the user config (the
/// default when it does not load).
fn own_wake(c: &Ctx, sync: &Env, turn_wake: &dyn TurnWake, try_no: u8) -> Option<Outcome> {
    let Ok(Some(ws)) = c.store.read() else { return None };
    let cfg = (c.config)().map(|m| m.mail).unwrap_or_default();
    Some(turn_wake.wake(c.paths, &ws, &c.pane, &cfg, sync.clock.now(), try_no))
}

fn unannounced(c: &Ctx) -> Option<Vec<String>> {
    let ids = unread_ids(c);
    let seen = mail_seen(c);
    ids.iter().any(|i| !seen.contains(i)).then_some(ids)
}

/// The end of an OpenCode turn (AU27; FX-33 F1, FX-35 F4): schedules try 1 of the wake with tmux.
fn schedule_after_turn(c: &Ctx, turn_wake: &dyn TurnWake) {
    if wake_stopped(c) || unannounced(c).is_none() {
        return;
    }
    let Ok(Some(ws)) = c.store.read() else { return };
    if ws.members.get(&c.pane).is_some_and(|m| m.direct) {
        return;
    }
    if let Err(e) = turn_wake.schedule(&ws, &c.dir.root) {
        elog(c, &format!("mail wake not scheduled: {e:#}"));
    }
}

/// M§7.3 for an OpenCode member, try `try_no` of a `mail-wake` job; a sent wake records the ids as announced.
fn wake_after_turn(c: &Ctx, sync: &Env, turn_wake: &dyn TurnWake, try_no: u8) {
    let Some(ids) = unannounced(c) else { return };
    if own_wake(c, sync, turn_wake, try_no) == Some(Outcome::Woken) {
        set_mail_seen(c, &ids);
    }
}

/// The `mail-wake` event (M§7.3; FX-35), by the rules of the core.
fn mail_wake_event(c: &Ctx, payload: &Value, sync: &Env, turn_wake: &dyn TurnWake) {
    let try_no = match payload.get("try").and_then(Value::as_u64) {
        Some(n) if (1..=u64::from(mail_wake::MAX_TRIES)).contains(&n) => n as u8,
        _ => {
            let shown = payload.get("try").map_or_else(|| "none".to_string(), |v| esc(&v.to_string()));
            slog(c.dir, c.event, &format!("try {shown} is not 1 to {}; no wake", mail_wake::MAX_TRIES));
            return;
        }
    };
    if wake_stopped(c) {
        return;
    }
    let Ok(Some(ws)) = c.store.read() else { return };
    let live = ws.members.get(&c.pane).and_then(|m| c.store.live_session(m));
    if live.as_deref() != Some(c.dir.root.as_path()) {
        return;
    }
    // Automatic enlistment E§5.7, E§9: a direct member has no pane, so there is no wake for it.
    if ws.members.get(&c.pane).is_some_and(|m| m.direct) {
        return;
    }
    match c.view.agent.spec().turn_end {
        TurnEnd::Wake => wake_after_turn(c, sync, turn_wake, try_no),
        TurnEnd::StopBlock => {
            if unread_mail(c) > 0 {
                own_wake(c, sync, turn_wake, try_no);
            }
        }
    }
}

/// The wake of one member's own pane from a hook (M§7.3; FX-33, FX-35). Tests replace it.
pub trait TurnWake {
    fn wake(&self, paths: &Paths, ws: &Workspace, key: &str, cfg: &MailConfig, now: SystemTime, try_no: u8) -> Outcome;
    /// Queues try 1 of the wake of the member of the live session folder `session_dir` with no delay (FX-35 F4).
    fn schedule(&self, ws: &Workspace, session_dir: &Path) -> anyhow::Result<()>;
}

/// The production hook wake: [`turn_wake_with`] through the tmux program `tmux`, with [`TmuxDefer`] for the zygo
/// program `zygo`.
pub struct TmuxTurnWake {
    pub tmux: PathBuf,
    pub zygo: PathBuf,
}

impl TmuxTurnWake {
    fn defer(&self) -> TmuxDefer {
        TmuxDefer { tmux: self.tmux.clone(), zygo: self.zygo.clone() }
    }
}

impl TurnWake for TmuxTurnWake {
    fn wake(&self, paths: &Paths, ws: &Workspace, key: &str, cfg: &MailConfig, now: SystemTime, try_no: u8) -> Outcome {
        let mux = mux::open(self.tmux.clone(), ws.tmux_socket.clone());
        turn_wake_with(paths, ws, key, cfg, now, &mux, &self.defer(), try_no)
    }

    fn schedule(&self, ws: &Workspace, session_dir: &Path) -> anyhow::Result<()> {
        self.defer().defer(ws, session_dir, Duration::ZERO, 1)
    }
}

/// The AU26 rule of a hook wake at the fixed clock `.0`.
struct HookProbe(SystemTime);

impl Probe for HookProbe {
    fn idle(&self, session_dir: &Path) -> bool {
        self.ready(session_dir, self.0) == Ready::Idle
    }
    fn now(&self) -> SystemTime {
        self.0
    }
    fn ready(&self, session_dir: &Path, now: SystemTime) -> Ready {
        mail_wake::ready_at(session_dir, now, mail_wake::HOOK_BOUND)
    }
}

/// Try `try_no` of the wake of the member `key` from a hook at `now` (M§7.3; FX-35).
#[allow(clippy::too_many_arguments)]
pub fn turn_wake_with(
    paths: &Paths,
    ws: &Workspace,
    key: &str,
    cfg: &MailConfig,
    now: SystemTime,
    mux: &dyn Multiplexer,
    defer: &dyn Defer,
    try_no: u8,
) -> Outcome {
    let store = Store::open(paths, &ws.id);
    let gap = crate::zc::parse_duration(&cfg.wake_gap).unwrap_or_else(|| {
        store.log_error(&format!("mail wake: [mail] wake_gap \"{}\" is not <n>s, <n>m, <n>h or <n>d; using 30s", esc(&cfg.wake_gap)));
        Duration::from_secs(30)
    });
    let out = mail_wake::wake(&store, ws, mux, key, gap, &HookProbe(now), mail_wake::HOOK_BOUND);
    mail_wake::settle(&store, ws, key, out, defer, try_no, gap, now)
}

/// The main loop: the input object has no `agent_id` key (W§9.1; D5).
fn main_loop(p: &Value) -> bool {
    !p.as_object().is_some_and(|o| o.contains_key("agent_id"))
}

/// The clock of the mail sync gap (S-C9).
pub trait Clock {
    fn now(&self) -> SystemTime;
}

/// The production clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The start of a detached zygo child: `zygo <args>`, stdin, stdout and stderr null, cwd `/`, a new session.
pub trait Spawner {
    fn start(&self, args: &[&str]) -> Result<(), String>;
}

/// The production spawner: on the build machine the program `zygo`; in the component `spawn.start` of the declared
/// program `zygo` (D44: the running zygo binary; the first argument is in `zygo_verbs`).
pub struct ZygoSpawner {
    pub zygo: PathBuf,
}

impl Spawner for ZygoSpawner {
    fn start(&self, args: &[&str]) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        let p = crate::sys::Prog::new("zygo");
        #[cfg(not(target_arch = "wasm32"))]
        let p = crate::sys::Prog::new(&self.zygo.to_string_lossy());
        crate::sys::start(&p.args(args), None).map(drop)
    }
}

/// The seams of the children of the hook: the clock of the mail sync gap and the spawner of `zygo ws snapshot` and
/// `zygo mail sync` (S§18, W§7.3).
pub struct Env {
    pub clock: Box<dyn Clock>,
    pub spawner: Box<dyn Spawner>,
}

/// The inputs of one call: the state paths, the process variables (`ZYGO_SESSION_DIR`), the user config (the
/// built-in and user layers; `core-config` scope `user` in the component), the children and the turn-end wake.
pub struct Inputs<'a> {
    pub paths: &'a Paths,
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    pub config: &'a dyn Fn() -> Result<Config, String>,
    pub sync: &'a Env,
    pub turn_wake: &'a dyn TurnWake,
}

/// `zygo hook workspace --event <event>` (W§9.1, D4, D5) after the core's consume rule: it checks the event, then
/// reads `ZYGO_SESSION_DIR` (none or empty: nothing), then parses the input, then the session folder, the view and
/// the marker. `pre-tool` can give the deny JSON of W§9.2, a Claude Code `prompt` the block JSON of AU86 or the mail
/// delivery line (M§7.2), a Claude Code `stop` the mail block JSON of M§7.1, and a main-loop `message` (FX-33) the
/// delivery line as plain text while `new/` holds mail; every other call gives `None`. `session` (main loop),
/// `prompt`, `stop` and `tool-end` start the mail sync child when sync is on and the gap has passed (S§8.1, S§8.4).
pub fn run(event: &str, stdin: &[u8], i: &Inputs) -> anyhow::Result<Option<String>> {
    if !EVENTS.contains(&event) {
        bail!("workspace: unknown event \"{}\"", esc(event));
    }
    let Some(sd) = (i.env)("ZYGO_SESSION_DIR").filter(|v| !v.is_empty()) else { return Ok(None) };
    let payload: Value = serde_json::from_slice(stdin)?;
    if !payload.is_object() {
        bail!("hook input is not a JSON object");
    }
    let dir = SessionDir::new(PathBuf::from(sd));
    let _budget = mail_wake::start_call();
    let Some(c) = member(event, &dir, i.paths, i.config)? else { return Ok(None) };
    let out = dispatch(&c, &payload, i)?;
    match c.mail_error.take() {
        Some(e) => bail!("{}", esc(&e)),
        None => Ok(out),
    }
}

/// The work of one event of a member (see [`run`]).
fn dispatch(c: &Ctx, payload: &Value, i: &Inputs) -> anyhow::Result<Option<String>> {
    let event = c.event;
    let (sync, turn_wake) = (i.sync, i.turn_wake);
    let main = main_loop(payload);
    if matches!(event, "prompt" | "stop" | "tool-end") || (event == "session" && main) {
        start_sync(c, sync);
    }
    match event {
        "pre-tool" => {
            if payload.get("tool_name").and_then(Value::as_str) == Some("Agent")
                && let Some(reason) = deny_reason(c)
            {
                return Ok(Some(deny_json(c.view.agent, reason)));
            }
            if main {
                change(c, &mut |a| a.tools_running = a.tools_running.saturating_add(1));
            }
        }
        "tool-end" if main => change(c, &mut |a| a.tools_running = a.tools_running.saturating_sub(1)),
        "prompt" => {
            if c.view.agent.spec().blocks_prompt_while_stopping
                && c.store.phase_unlocked() == Some(Phase::Stopping)
                && !c.store.op_lock_free()
                && !direct(c)
            {
                let block = HookReply::Block { reason: STOPPING, suppress_prompt: false };
                return Ok(Some((c.view.agent.spec().hook_output)(&block).to_string()));
            }
            if main {
                change(c, &mut start_turn);
                match c.view.agent.spec().session_text {
                    SessionText::StartHook => {
                        let n = unread_mail(c);
                        if n > 0 {
                            let line = delivery_line(n);
                            let reply = HookReply::Context { event: "UserPromptSubmit", text: &line };
                            return Ok(Some((c.view.agent.spec().hook_output)(&reply).to_string()));
                        }
                    }
                    SessionText::PerRequest => {}
                }
            }
        }
        "stop" if main => {
            if payload.get("hook_event_name").and_then(Value::as_str) == Some("Stop") && payload.get("stop_hook_active") == Some(&Value::Bool(false))
            {
                let n = unread_mail(c);
                if n > 0 && (!matches!(c.store.phase_unlocked(), Some(Phase::Draining | Phase::Stopping)) || direct(c)) {
                    let reason = delivery_line(n);
                    return Ok(Some((c.view.agent.spec().hook_output)(&HookReply::Block { reason: &reason, suppress_prompt: false }).to_string()));
                }
            }
            change(c, &mut |a| {
                a.busy = false;
                a.tools_running = 0;
            });
            match c.view.agent.spec().turn_end {
                TurnEnd::Wake => schedule_after_turn(c, turn_wake),
                TurnEnd::StopBlock => {}
            }
        }
        "message" if main => {
            if main_session(c, payload_id(payload, "sessionID")) {
                let ids = unread_ids(c);
                if !ids.is_empty() {
                    set_id_file(c, MAIL_OFFERED, &ids);
                    return Ok(Some(delivery_line(ids.len())));
                }
            }
        }
        "message-seen" if main => {
            if main_session(c, payload_id(payload, "sessionID")) {
                ack_offered(c);
            }
        }
        "mail-wake" if main => mail_wake_event(c, payload, sync, turn_wake),
        "session-end" if main => change(c, &mut |a| a.tools_running = 0),
        "session" if main => {
            let id = payload_id(payload, "sessionID");
            record_session(c, id, sync);
            if let Some(id) = id {
                bind_note(c, id);
            }
        }
        "subagent-start" => {
            if let Some(id) = payload_id(payload, "agent_id") {
                let ty = payload.get("agent_type").and_then(Value::as_str).unwrap_or("");
                change(c, &mut |a| a.subagent_start(id, ty));
            }
        }
        "subagent-stop" => {
            if let Some(id) = payload_id(payload, "agent_id") {
                change(c, &mut |a| {
                    a.subagent_stop(id);
                });
            }
        }
        _ => {}
    }
    Ok(None)
}

/// The delivery line of `n` unread messages (M§7.2): the prompt line, the `message` line and the Stop reason.
pub fn delivery_line(n: usize) -> String {
    format!("zygo: {n} new messages; read them with mail_read")
}

/// `mail/sync/last_start` of the workspace `ws_id` (S§8.4).
fn last_start_path(paths: &Paths, ws_id: &str) -> PathBuf {
    paths.workspaces_dir().join(ws_id).join("mail").join("sync").join("last_start")
}

/// The whole seconds of `now` since the Unix epoch; `0` before it.
fn unix_secs(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// S§8.4: no `last_start` read, `now - last_start >= gap`, or `last_start` later than `now`.
fn due(path: &Path, now: SystemTime, gap: Duration) -> bool {
    let last = read_session_file(path).ok().flatten().and_then(|b| std::str::from_utf8(&b).ok()?.trim().parse::<u64>().ok());
    let Some(last) = last else { return true };
    unix_secs(now).checked_sub(last).is_none_or(|d| d >= gap.as_secs())
}

/// Writes the start time (W-C4, M-C4: `mail/` and `mail/sync/` checked, `0700`, no link; then an atomic write).
fn write_last_start(paths: &Paths, ws_id: &str, unix: u64) -> anyhow::Result<()> {
    let path = last_start_path(paths, ws_id);
    let mail = paths.workspaces_dir().join(ws_id).join("mail");
    crate::mail::ensure_mail_dir(&mail)?;
    let dir = path.parent().ok_or_else(|| anyhow!("write_atomic: the path has no folder"))?;
    crate::mail::ensure_mail_dir(dir)?;
    crate::zcore::session_dir::write_atomic(&path, unix.to_string().as_bytes())?;
    #[cfg(unix)]
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

/// Starts the mail sync child of the member's workspace by the gap of S§8.4 (S§8.1): `zygo mail sync --ws-id <id>
/// --background`. A config that does not load, no `[mail.workspace.*]` table, no `workspace.json` or sync off:
/// nothing. A failure gives one `errors.log` line (S-C1).
fn start_sync(c: &Ctx, sync: &Env) {
    let Ok(m) = (c.config)() else { return };
    if m.mail.workspace.is_empty() {
        return;
    }
    let Ok(Some(ws)) = c.store.read() else { return };
    let Ok(s) = crate::mail::sync_for_workspace(&m, &ws) else { return };
    let now = sync.clock.now();
    if !due(&last_start_path(c.paths, &c.ws_id), now, s.sync_gap) {
        return;
    }
    if let Err(e) = write_last_start(c.paths, &c.ws_id, unix_secs(now)) {
        return elog(c, &format!("cannot write mail/sync/last_start: {e:#}"));
    }
    if let Err(e) = sync.spawner.start(&["mail", "sync", "--ws-id", &c.ws_id, "--background"]) {
        elog(c, &format!("cannot start the mail sync child: {e}"));
    }
}

/// `drain_block_dispatch` of the user config (W§9.2, W-C5); a config that does not load counts as `true` (D16).
fn block_dispatch(c: &Ctx) -> bool {
    (c.config)().map_or(true, |m| m.workspace.drain_block_dispatch)
}

/// The deny reason of an `Agent` call (W§9.2, AU83, D16).
fn deny_reason(c: &Ctx) -> Option<&'static str> {
    match c.store.phase_unlocked() {
        Some(Phase::Draining) if block_dispatch(c) && !c.store.op_lock_free() && !direct(c) => Some(DRAINING),
        Some(Phase::Stopping) if !c.store.op_lock_free() && !direct(c) => Some(STOPPING),
        _ => None,
    }
}

/// True for a member with no pane (automatic enlistment E§5.7).
fn direct(c: &Ctx) -> bool {
    matches!(c.store.read(), Ok(Some(ws)) if ws.members.get(&c.pane).is_some_and(|m| m.direct))
}

fn deny_json(agent: Agent, reason: &str) -> String {
    (agent.spec().hook_output)(&HookReply::Deny { reason }).to_string()
}

/// The id at `key` of a payload: a non-empty string.
fn payload_id<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The closure of `Store::update` found nothing to change (D8).
#[derive(Debug)]
struct Unchanged;

impl std::fmt::Display for Unchanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unchanged")
    }
}

impl std::error::Error for Unchanged {}

/// A state folder that is a link or not a folder gets its line in the session log; every other error one
/// `errors.log` line (D14).
fn log_state(c: &Ctx, e: &StateError) {
    match e {
        StateError::NotADirectory { .. } => slog(c.dir, c.event, &e.to_string()),
        _ => elog(c, &e.to_string()),
    }
}

/// The member record at a start, in one write (AU60, AU92, AU104, C8, W§7.4; D8, D9), by the rules of the core.
fn record_session(c: &Ctx, id: Option<&str>, sync: &Env) {
    match c.store.read() {
        Ok(Some(_)) => {}
        Ok(None) => return,
        Err(e) => return log_state(c, &e),
    }
    let session = c.view.session.clone();
    let mut id_changed = false;
    let mut is_direct = false;
    let result = c.store.update(mail_wake::bound(snapshot::HOOK_WAIT), &mut |w| {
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
    if is_direct {
        return;
    }
    let want = id_changed.then_some(false);
    let taken = snapshot::take_pending(c.paths, &c.ws_id);
    if want.is_some() || taken.is_some() {
        start_snapshot(c, sync, taken == Some(true));
    }
}

/// Starts `zygo ws snapshot --ws-id <id> [--force]` detached (W§7.3, D15); a child that cannot start queues the flag
/// again and writes one `errors.log` line.
fn start_snapshot(c: &Ctx, sync: &Env, force: bool) {
    let mut args = vec!["ws", "snapshot", "--ws-id", c.ws_id.as_str()];
    if force {
        args.push("--force");
    }
    if let Err(e) = sync.spawner.start(&args) {
        match snapshot::queue_pending(c.paths, &c.ws_id, force) {
            Ok(()) => elog(c, &format!("cannot start the snapshot: {e}; snapshot.pending set again")),
            Err(q) => elog(c, &format!("cannot start the snapshot: {e}; snapshot.pending not set: {q:#}")),
        }
    }
}

/// `true` when `m` belongs to zygo session `session`.
fn record_of(m: &MemberRecord, session: &str) -> bool {
    m.pending.as_ref().is_some_and(|p| p.zygo_session == session) || m.zygo_session.as_deref() == Some(session)
}

/// The note rule of the OpenCode `session` call with agent session `id` (W§9.4, AU104; D10): inputs with no
/// `agent_session` get `id`; inputs bound to `id` stay; inputs bound to another id are removed. The view is changed as
/// a JSON object, so every other field stays. A read or save error writes one session-log line.
fn bind_note(c: &Ctx, id: &str) {
    let applied = || -> anyhow::Result<()> {
        let path = c.dir.view_json();
        let Some(bytes) = crate::own::read(c.dir, "view.json")? else { return Ok(()) };
        let mut v: Value = serde_json::from_slice(&bytes).map_err(|e| anyhow!("{}: {e}", path.display()))?;
        let Some(w) = v.get_mut("workspace").and_then(Value::as_object_mut) else { return Ok(()) };
        let Some(n) = w.get_mut("resume_note").filter(|n| !n.is_null()) else { return Ok(()) };
        match n.get("agent_session").and_then(Value::as_str) {
            None => {
                let Some(o) = n.as_object_mut() else { return Ok(()) };
                o.insert("agent_session".into(), Value::String(id.to_string()));
            }
            Some(o) if o == id => return Ok(()),
            Some(_) => {
                w.insert("resume_note".into(), Value::Null);
            }
        }
        crate::own::write(c.dir, "view.json", &serde_json::to_vec(&v)?)
    };
    if let Err(e) = applied() {
        slog(c.dir, c.event, &format!("{e:#}"));
    }
}
