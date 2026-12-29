//! The wake of an idle member after a send or an import (M§7.3), moved out of the core (the hidden verb `zygo mail
//! wake`): the idle rules are the host call `probe.idle` (`zygo:host@1.3.0`, the rules that `zygo down` uses); the
//! pane is found and typed into through `tmux`, and a member in the quiet window or inside `wake_gap` gets one retry
//! through the hook `mail-wake` of the core (`zygo hook workspace --event mail-wake`), as before.
//!
//! The logic is plain Rust over [`WakeSys`]; the component gives the host calls (`WasmWake` in `lib.rs`). No mail
//! subject, body, address, host or member name goes into a log line (M-C5): a line holds a pane key at most.
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::store::{valid_pane_key, Paths, Workspace};
use crate::sync::core::parse_duration;
use crate::text::{esc, rfc3339};
use crate::Held;

/// The text typed into the pane of an idle member (M§7.3 step 2). It holds no mail text (M-C5).
pub const WAKE_TEXT: &str = "zygo: you have mail; read it with mail_read";

const PANE_OPTION: &str = "@zygo-pane";
const WS_OPTION: &str = "@zygo-ws";
const WAKE_FILE: &str = "wake.json";
const LOCK: &str = "wake.lock";
/// The bound of one proxy status call (the sender's bound of M§7.3 "Waits").
pub const STATUS_BOUND_MS: u32 = 2000;
/// The wait for the wake lock of a maildir; the host also stops it at the end of the call.
const LOCK_WAIT_MS: u32 = 10_000;
/// The bound of the wake lock and of `probe.idle` on a hook path (M§7.3 "Waits"; AU56).
const HOOK_BOUND_MS: u32 = 1000;
/// The last try of a wake that meets the quiet window or `wake_gap`: the first wake is try 1, its retries 2 to 4
/// (M§7.3; FX-35 F1). The plugin `zygo-workspace` (`hook.rs`) keeps the same number for its range check.
pub const MAX_TRIES: u8 = 4;
/// The time that the entry [`wake_own`] may use for its waits, from its start. The hook that execs it has 3.5 s of its
/// 4.5 s limit for the child and its start; the rest is for the reply.
pub const OWN_BUDGET_MS: u32 = 2500;
/// The time of the budget that the hook gave the child that the child uses before its plugin call starts: the start of
/// the process and the load of the plugin. The own budget is the budget given less this, at most [`OWN_BUDGET_MS`].
pub const START_MARGIN_MS: u32 = 600;

/// The own budget of the entry [`wake_own`]: [`OWN_BUDGET_MS`], or less when the hook passed the time that it has left
/// (`--budget-ms`), less [`START_MARGIN_MS`].
pub fn own_budget_ms(given_ms: Option<u32>) -> u32 {
    given_ms.map_or(OWN_BUDGET_MS, |g| g.saturating_sub(START_MARGIN_MS).min(OWN_BUDGET_MS))
}
/// A tmux call may always run this long, also when the budget is spent, so the Enter of a wake is never cut off.
pub const TMUX_FLOOR_MS: u32 = 500;
/// The time that a wake needs left before it types: the text and the Enter, each at most [`TMUX_FLOOR_MS`].
const SEND_MIN_MS: u32 = 2 * TMUX_FLOOR_MS;
/// The bound of one tmux call on a call budget: the time `left_ms`, less `reserve_ms` for the calls after it, and
/// at least [`TMUX_FLOOR_MS`], so a call that follows a reserved one always has its floor.
pub fn tmux_bound_ms(left_ms: u32, reserve_ms: u32) -> u32 {
    left_ms.saturating_sub(reserve_ms).max(TMUX_FLOOR_MS)
}
/// The `wake_gap` used when the configured one does not parse (M§11 default).
const DEFAULT_GAP_MS: u64 = 30_000;
/// The longest line of `errors.log`.
const ERROR_LINE_MAX: usize = 500;

/// The bounds of the two waits of a wake that are not tmux calls: the wake lock and `probe.idle`.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub lock_ms: u32,
    pub idle_ms: u32,
}

/// The sender's bounds (M§7.3 "Waits"): the host also stops the call at its limit.
pub const SENDER: Bounds = Bounds { lock_ms: LOCK_WAIT_MS, idle_ms: STATUS_BOUND_MS };
/// The bounds of the own-pane wake of a hook.
pub const HOOK: Bounds = Bounds { lock_ms: HOOK_BOUND_MS, idle_ms: HOOK_BOUND_MS };

/// The answer of `probe.idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idle {
    Idle,
    /// Only the quiet window is open: the milliseconds left in it.
    Quiet(u32),
    Busy,
}

/// The result of one wake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The text and the Enter were sent.
    Woken,
    /// The member is not idle, or it sends no member events.
    Busy,
    /// Only the quiet window is open: the value is the rest of it. Nothing was locked or sent.
    Quiet(Duration),
    /// A `Quiet` or `Gap` wake for which a retry after the value was queued with tmux.
    Deferred(Duration),
    /// The key is not a pane key or not a member, its launcher is not live, or its maildir is missing.
    NotLive,
    /// `@zygo-ws` of the session or `@zygo-pane` of the pane is not this workspace's or this key's, or two panes hold
    /// the key.
    Mismatch,
    /// The last wake was within `wake_gap`.
    Gap,
    /// No pane of the session holds the key, or the member has none.
    NoPane,
    /// A tmux or file error; it is in `errors.log`.
    Failed(String),
}

/// The host calls of the wake.
pub trait WakeSys {
    /// The wall clock, in ms since the Unix epoch.
    fn now_ms(&self) -> u64;
    /// An exclusive lock of the root path `path`, waiting at most `wait_ms`: `Ok(None)` when it stayed held.
    fn lock(&self, path: &str, wait_ms: u32) -> Result<Option<Held>, String>;
    /// `probe.idle`: the idle rules of the session `session`, with its status call stopped after `bound_ms`.
    fn idle(&self, session: &str, bound_ms: u32) -> Result<Idle, String>;
    /// The milliseconds left of the call budget; `u32::MAX` when no budget runs. Each wait is cut to it.
    fn left_ms(&self) -> u32;
    /// `sessions.live`: the session folder holds a token and a live launcher.
    fn live(&self, session: &str) -> bool;
    /// `tmux <args>`: its output when it exits 0, else its error text.
    fn tmux(&self, args: &[String]) -> Result<String, String>;
    /// `tmux <args>` with the call stopped at [`tmux_bound_ms`] of the time left and `reserve_ms`: a call that must
    /// leave time for the next one (the text before its Enter). A host with no budget ignores `reserve_ms`.
    fn tmux_reserving(&self, args: &[String], _reserve_ms: u32) -> Result<String, String> {
        self.tmux(args)
    }
    /// The absolute path of the running zygo binary.
    fn zygo(&self) -> String;
    /// The folder of the session folders, when the host gives it.
    fn sessions_dir(&self) -> Option<PathBuf>;
    /// `core-config.section("mail", user)`.
    fn mail_section(&self) -> Result<Option<String>, String>;
}

/// Wakes each of `keys` after a send or an import (M§7.3) and queues the retry of a member in the quiet window or
/// inside `wake_gap` (try 1). Returns each key with its settled outcome. A workspace that cannot be read gives no
/// wake and one `errors.log` line.
pub fn after_send<S: WakeSys>(sys: &S, p: &Paths<'_>, keys: &[String]) -> Vec<(String, Outcome)> {
    if keys.is_empty() {
        return Vec::new();
    }
    let ws = match p.read_workspace() {
        Ok(Some(ws)) => ws,
        Ok(None) => return Vec::new(),
        Err(e) => {
            log_error(p, sys.now_ms(), &format!("mail wake: {e}"));
            return Vec::new();
        }
    };
    wake_all(sys, p, &ws, keys)
}

/// Total budget for multi-member `wake_all` inside `tool.mail_send` (30 s plugin limit; reserve 5 s margin).
const WAKE_ALL_BUDGET_MS: u64 = 25_000;

/// Wakes each of `keys` of the workspace record `ws` with the sender's bounds and settles each outcome as try 1.
/// Bounds total elapsed time across all recipients so a multi-member `mail_send` never faults on the tool deadline.
pub fn wake_all<S: WakeSys>(sys: &S, p: &Paths<'_>, ws: &Workspace, keys: &[String]) -> Vec<(String, Outcome)> {
    let gap = gap_of(sys, p);
    let start = sys.now_ms();
    keys.iter()
        .map(|key| {
            let elapsed = sys.now_ms().saturating_sub(start);
            let left = WAKE_ALL_BUDGET_MS.saturating_sub(elapsed).min(u64::from(u32::MAX)) as u32;
            if left == 0 {
                let out = settle(sys, p, ws, key, Outcome::Gap, gap, 1);
                return (key.clone(), out);
            }
            let bounds = Bounds { idle_ms: SENDER.idle_ms.min(left), lock_ms: SENDER.lock_ms.min(left) };
            let out = wake(sys, p, ws, key, gap, bounds);
            let out = settle(sys, p, ws, key, out, gap, 1);
            (key.clone(), out)
        })
        .collect()
}

/// What the entry `wake-own` does (M§7.3): try `n` of the wake now, or the queue of try 1 with no delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    /// Try 1 to [`MAX_TRIES`]: wake now with the hook bounds, then settle.
    Try(u8),
    /// Queue try 1 with no delay (the end of an OpenCode turn); nothing is checked or typed now.
    Queue,
}

impl Own {
    /// `1` to [`MAX_TRIES`] or `queue`; any other text is `None`.
    pub fn parse(text: &str) -> Option<Own> {
        if text == "queue" {
            return Some(Own::Queue);
        }
        let n: u8 = text.parse().ok().filter(|_| text.bytes().all(|b| b.is_ascii_digit()))?;
        (1..=MAX_TRIES).contains(&n).then_some(Own::Try(n))
    }
}

/// The wake of the own pane of a member from its hook (the entry `wake-own`): the hook gates (phase, live session,
/// turn end, unread mail) are the caller's. `Own::Try` wakes the member `key` with the hook bounds and the call budget
/// of `sys` and settles try `n`; `Own::Queue` queues try 1 with no delay. A key that is not a pane key wakes nothing.
pub fn wake_own<S: WakeSys>(sys: &S, p: &Paths<'_>, ws: &Workspace, key: &str, own: Own) -> Outcome {
    if !valid_pane_key(key) {
        return Outcome::NotLive;
    }
    match own {
        Own::Try(n) => {
            let gap = gap_of(sys, p);
            let out = wake(sys, p, ws, key, gap, HOOK);
            settle(sys, p, ws, key, out, gap, n)
        }
        Own::Queue => {
            let Some(session) = ws.members.get(key).and_then(|m| live_session(sys, m)) else { return Outcome::NotLive };
            match defer(sys, ws, &session, Duration::ZERO, 1) {
                Ok(()) => Outcome::Deferred(Duration::ZERO),
                Err(e) => {
                    log_error(p, sys.now_ms(), &format!("mail wake {key}: deferral not queued: {e}"));
                    Outcome::Failed(e)
                }
            }
        }
    }
}

impl Outcome {
    /// The word of the entry `wake-own` for this outcome. A pane that is not this workspace's or this key's is
    /// `no-pane`: nothing was typed.
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Woken => "woken",
            Outcome::Busy => "busy",
            Outcome::Gap => "gap",
            Outcome::Quiet(_) => "quiet",
            Outcome::NoPane | Outcome::Mismatch => "no-pane",
            Outcome::NotLive => "not-live",
            Outcome::Deferred(_) => "deferred",
            Outcome::Failed(_) => "failed",
        }
    }
}

/// `[mail] wake_gap` in ms; one that does not parse is 30 s with one `errors.log` line (A7).
fn gap_of<S: WakeSys>(sys: &S, p: &Paths<'_>) -> u64 {
    let text = sys.mail_section().ok().flatten().unwrap_or_default();
    let configured = text.parse::<toml::Table>().ok().and_then(|t| t.get("wake_gap").and_then(|v| v.as_str().map(str::to_string)));
    let Some(gap) = configured else { return DEFAULT_GAP_MS };
    match parse_duration(&gap) {
        Some(d) => u64::try_from(d.as_millis()).unwrap_or(u64::MAX),
        None => {
            log_error(p, sys.now_ms(), &format!("mail wake: [mail] wake_gap \"{}\" is not <n>s, <n>m, <n>h or <n>d; using 30s", esc(&gap)));
            DEFAULT_GAP_MS
        }
    }
}

/// Wakes the member `key` when it is idle (M§7.3): checks the key, the member and its maildir, asks `probe.idle`, waits
/// for the wake lock of the maildir, checks `wake_gap`, `@zygo-ws` and `@zygo-pane`, types [`WAKE_TEXT`] and Enter, then
/// writes `wake.json`. It returns at the first check that fails; a member in the quiet window gives `Quiet` before the
/// lock. Only `Failed` writes an `errors.log` line.
pub fn wake<S: WakeSys>(sys: &S, p: &Paths<'_>, ws: &Workspace, key: &str, gap_ms: u64, bounds: Bounds) -> Outcome {
    let now = sys.now_ms();
    let fail = |e: &dyn std::fmt::Display| {
        log_error(p, now, &format!("mail wake {key}: {e}"));
        Outcome::Failed(e.to_string())
    };
    if !valid_pane_key(key) {
        return Outcome::NotLive;
    }
    let Some(m) = ws.members.get(key) else { return Outcome::NotLive };
    // A member with no pane (automatic enlistment) has nothing to type into: no call, no lock, no log line.
    if m.direct {
        return Outcome::NoPane;
    }
    let Some(session) = live_session(sys, m) else { return Outcome::NotLive };
    // A missing maildir (a forgotten pane) is not created again (review fix R9).
    let md = p.mail_dir().join(key);
    if !fs::symlink_metadata(&md).is_ok_and(|t| t.is_dir()) {
        return Outcome::NotLive;
    }
    if m.launch.as_ref().is_some_and(|l| l.events_off) {
        return Outcome::Busy;
    }
    match sys.idle(&session, bounds.idle_ms.min(sys.left_ms())) {
        Ok(Idle::Idle) => {}
        Ok(Idle::Busy) => return Outcome::Busy,
        Ok(Idle::Quiet(left)) => return Outcome::Quiet(Duration::from_millis(left.into())),
        // The host has no idle rules, or the call failed: nothing is typed (the AU26 rule cannot be said to hold).
        Err(e) => return fail(&format!("idle: {e}")),
    }
    // The sender waits for the lock (A1): a holder that woke the pane wrote `woken_at`, so the gap rule below skips.
    let _lock = match sys.lock(&p.lock_path(&format!("mail/{key}/{LOCK}")), bounds.lock_ms.min(sys.left_ms())) {
        Ok(Some(h)) => h,
        Ok(None) => return fail(&"wake.lock not taken"),
        Err(e) => return fail(&e),
    };
    if sys.sessions_dir().is_some_and(|dir| handoff_reserved(&dir.join(&session), sys.now_ms() / 1000)) {
        return Outcome::Busy;
    }
    if read_woken(&md.join(WAKE_FILE)).is_some_and(|w| within(now, w, gap_ms)) {
        return Outcome::Gap;
    }
    let pane = match find_pane(sys, ws, key) {
        Ok(Some(id)) => id,
        Ok(None) => return Outcome::NoPane,
        Err(Check::Mismatch) => return Outcome::Mismatch,
        Err(Check::Tmux(e)) => return fail(&e),
    };
    // No text is typed unless the text and its Enter both fit: a wake is never cut between them.
    if sys.left_ms() < SEND_MIN_MS {
        return fail(&"call budget spent");
    }
    // The text call is cut so that the Enter keeps its floor inside the budget.
    let sent = sys
        .tmux_reserving(&targs(ws, &["send-keys", "-t", &pane, "-l", "--", WAKE_TEXT]), TMUX_FLOOR_MS)
        .and_then(|_| sys.tmux(&targs(ws, &["send-keys", "-t", &pane, "Enter"])));
    if let Err(e) = sent {
        return fail(&e);
    }
    // Written after the text and the Enter (FX-35 F4): a wake that fails or is killed before this point leaves no
    // `woken_at`, so the next wake types the text again; a duplicate, never a lost wake.
    if let Err(e) = write_woken(&md.join(WAKE_FILE), now) {
        log_error(p, now, &format!("mail wake {key}: wake.json not written: {e}"));
    }
    Outcome::Woken
}

/// An unreadable or invalid owner keeps the session reserved, as in the workspace sender.
fn handoff_reserved(root: &std::path::Path, now: u64) -> bool {
    let data = match fs::read(root.join("handoff-owner")) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(_) => return true,
    };
    if data.len() > 16384 {
        return true;
    }
    let Ok(owner) = serde_json::from_slice::<serde_json::Value>(&data) else { return true };
    match (owner.get("expiry").and_then(|v| v.as_u64()), owner.get("old_id").and_then(|v| v.as_str()), owner.get("nonce").and_then(|v| v.as_str())) {
        (Some(expiry), Some(_), Some(_)) => expiry > now,
        _ => true,
    }
}

/// The live session of a member (D14): the pending one when live, else the member's own; an id that is not ASCII
/// letters and digits is not looked up.
fn live_session<S: WakeSys>(sys: &S, m: &crate::store::Record) -> Option<String> {
    if !m.addressable() {
        return None;
    }
    let pending = m.pending.as_ref().map(|p| p.zygo_session.as_str());
    pending
        .into_iter()
        .chain(m.zygo_session.as_deref())
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .find(|id| sys.live(id))
        .map(str::to_string)
}

/// The end of try `try_no` of a wake of `key` (M§7.3): a wake of an idle member that met the quiet window
/// (`Quiet(left)`) or `wake_gap` (`Gap`) queues try `try_no + 1` and gives `Deferred` with its delay: the rest of the
/// window, or of the gap (`woken_at + gap - now` from `wake.json`; none readable: 0), rounded up to whole seconds,
/// plus 1 s. Before the gap's end the retry's own checks (unread mail, idle, lock, gap) skip a real duplicate. At try
/// [`MAX_TRIES`] the outcome is returned as it is with one `errors.log` line and no deferral. A deferral that fails
/// gives `Failed` with one `errors.log` line; every other outcome is returned as it is.
fn settle<S: WakeSys>(sys: &S, p: &Paths<'_>, ws: &Workspace, key: &str, out: Outcome, gap_ms: u64, try_no: u8) -> Outcome {
    let now = sys.now_ms();
    let left = match out {
        Outcome::Quiet(left) => left,
        Outcome::Gap if valid_pane_key(key) => {
            let woken = read_woken(&p.mail_dir().join(key).join(WAKE_FILE));
            Duration::from_millis(woken.and_then(|w| w.checked_add(gap_ms)).map_or(0, |end| end.saturating_sub(now)))
        }
        _ => return out,
    };
    if try_no >= MAX_TRIES {
        log_error(p, now, &format!("mail wake {key}: try {try_no} of {MAX_TRIES} met the quiet window or wake_gap; no retry left"));
        return out;
    }
    let Some(session) = ws.members.get(key).and_then(|m| live_session(sys, m)) else { return Outcome::NotLive };
    let after = Duration::from_secs(whole_secs(left) + 1);
    match defer(sys, ws, &session, after, try_no + 1) {
        Ok(()) => Outcome::Deferred(after),
        Err(e) => {
            log_error(p, now, &format!("mail wake {key}: deferral not queued: {e}"));
            Outcome::Failed(e)
        }
    }
}

/// Queues try `try_no` with one `run-shell -b` on the workspace's own tmux server.
fn defer<S: WakeSys>(sys: &S, ws: &Workspace, session: &str, after: Duration, try_no: u8) -> Result<(), String> {
    let dir = sys.sessions_dir().ok_or_else(|| "the host gives no sessions folder".to_string())?.join(session);
    let command = deferred_command(&sys.zygo(), &dir.to_string_lossy(), after, try_no)
        .ok_or_else(|| "the zygo path or the session path is not safe to quote".to_string())?;
    sys.tmux(&targs(ws, &["run-shell", "-b", &command])).map(|_| ())
}

/// The shell command of a deferred wake (M§7.3): `sleep <s>; printf '%s' '{"try":<n>}' | ZYGO_SESSION_DIR='<dir>'
/// '<zygo>' hook workspace --agent claude-code --event mail-wake >/dev/null 2>&1`, `<s>` = `after` rounded up to whole
/// seconds, each `#` doubled (AU55). `None` when a path holds a quote, a backslash, a `$` or a control character (AU54).
pub fn deferred_command(zygo: &str, session_dir: &str, after: Duration, try_no: u8) -> Option<String> {
    let safe = |s: &str| !s.chars().any(|c| matches!(c, '\'' | '"' | '\\' | '$') || c.is_control());
    if !safe(zygo) || !safe(session_dir) {
        return None;
    }
    let s = whole_secs(after);
    Some(
        format!(
            "sleep {s}; printf '%s' '{{\"try\":{try_no}}}' | ZYGO_SESSION_DIR='{session_dir}' '{zygo}' hook workspace --agent \
             claude-code --event mail-wake >/dev/null 2>&1"
        )
        .replace('#', "##"),
    )
}

/// `d` rounded up to whole seconds.
fn whole_secs(d: Duration) -> u64 {
    d.as_secs() + u64::from(d.subsec_nanos() > 0)
}

/// Why a pane check stopped a wake.
enum Check {
    Mismatch,
    Tmux(String),
}

/// The tmux arguments: `-S <socket>` when the workspace has one, `-u`, then `rest`.
fn targs(ws: &Workspace, rest: &[&str]) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(s) = &ws.tmux_socket {
        a.push("-S".to_string());
        a.push(s.to_string_lossy().into_owned());
    }
    a.push("-u".to_string());
    a.extend(rest.iter().map(|s| (*s).to_string()));
    a
}

/// The output of a `show-options -qv` call without its last newline; none when it is empty.
fn shown(out: String) -> Option<String> {
    let v = out.strip_suffix('\n').unwrap_or(&out).to_string();
    (!v.is_empty()).then_some(v)
}

/// M§7.3 step 1: the session's `@zygo-ws` is the workspace id, exactly one pane holds `key`, and that pane's
/// `@zygo-pane`, read again just before the send, is `key`. `Ok(None)`: no pane holds `key`.
fn find_pane<S: WakeSys>(sys: &S, ws: &Workspace, key: &str) -> Result<Option<String>, Check> {
    let target = format!("={}:", ws.tmux_session);
    let ws_option = sys.tmux(&targs(ws, &["show-options", "-qv", "-t", &target, "--", WS_OPTION])).map_err(Check::Tmux)?;
    if shown(ws_option).as_deref() != Some(ws.id.as_str()) {
        return Err(Check::Mismatch);
    }
    let list = sys.tmux(&targs(ws, &["list-panes", "-s", "-t", &target, "-F", "#{pane_id}|#{@zygo-pane}"])).map_err(Check::Tmux)?;
    let mut ids: Vec<&str> = list.lines().filter_map(|l| l.split_once('|')).filter(|(_, k)| *k == key).map(|(id, _)| id).collect();
    if ids.len() > 1 {
        return Err(Check::Mismatch);
    }
    let Some(id) = ids.pop() else { return Ok(None) };
    if !id.strip_prefix('%').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
        return Err(Check::Tmux(format!("invalid tmux pane id: {}", esc(id))));
    }
    let pane_option = sys.tmux(&targs(ws, &["show-options", "-p", "-qv", "-t", id, "--", PANE_OPTION])).map_err(Check::Tmux)?;
    match shown(pane_option) {
        Some(v) if v == key => Ok(Some(id.to_string())),
        _ => Err(Check::Mismatch),
    }
}

/// True when `now` and `woken` (ms) are less than `gap` apart, in either direction (A3).
fn within(now: u64, woken: u64, gap_ms: u64) -> bool {
    now.abs_diff(woken) < gap_ms
}

/// `woken_at` of `wake.json` in ms; `None` when the file is missing, cannot be read, is a link or is not a regular
/// file, does not parse, or holds no RFC 3339 UTC `woken_at` (A2).
fn read_woken(path: &Path) -> Option<u64> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(4096).read_to_end(&mut bytes).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    parse_utc_ms(v.get("woken_at")?.as_str()?)
}

/// Writes `{"woken_at":"<RFC 3339, UTC, with milliseconds>"}` to `path` (A2). The fraction of a second is kept, so the
/// gap is never shorter than `wake_gap` (review fix R7).
fn write_woken(path: &Path, now_ms: u64) -> std::io::Result<()> {
    let at = format!("{}.{:03}Z", rfc3339(now_ms / 1000).trim_end_matches('Z'), now_ms % 1000);
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(&serde_json::json!({ "woken_at": at }))?)?;
    fs::rename(&tmp, path)
}

/// `YYYY-MM-DDTHH:MM:SS[.fraction]Z` (or `+00:00`) as ms since the Unix epoch; the fraction is cut to ms.
fn parse_utc_ms(s: &str) -> Option<u64> {
    let s = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    let (date_time, frac) = match s.split_once('.') {
        Some((a, f)) if !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()) => (a, f),
        Some(_) => return None,
        None => (s, ""),
    };
    let (date, time) = date_time.split_once('T')?;
    let num = |t: &str, len: usize| (t.len() == len && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<i64>().ok()).flatten();
    let mut d = date.split('-');
    let (y, m, day) = (num(d.next()?, 4)?, num(d.next()?, 2)?, num(d.next()?, 2)?);
    let mut t = time.split(':');
    let (h, mi, sec) = (num(t.next()?, 2)?, num(t.next()?, 2)?, num(t.next()?, 2)?);
    if d.next().is_some() || t.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&day) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    // Days from civil (H. Hinnant).
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = u64::try_from(days * 86_400 + h * 3600 + mi * 60 + sec).ok()?;
    let millis: u64 = format!("{frac:0<3}")[..3].parse().ok().filter(|_| !frac.is_empty()).unwrap_or(0);
    Some(secs * 1000 + millis)
}

/// Adds the line `<unix seconds> <text>` to `errors.log` of the workspace folder. The caller has no place to report a
/// failure of the log, so every error is ignored; a link or an entry that is not a regular file is not written.
fn log_error(p: &Paths<'_>, now_ms: u64, line: &str) {
    use std::io::Write;
    let path = p.ws_dir().join("errors.log");
    match fs::symlink_metadata(&path) {
        Ok(m) if !m.is_file() => return,
        Err(e) if e.kind() != ErrorKind::NotFound => return,
        _ => {}
    }
    let text = line.replace(['\n', '\r'], " ");
    let mut end = text.len().min(ERROR_LINE_MAX);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {}", now_ms / 1000, &text[..end]);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;
    use crate::store::Record;

    const ID: &str = "0123456789abcdef";
    const KEY: &str = "kelena222";
    /// 2023-11-14T22:13:20Z in ms.
    const T0: u64 = 1_700_000_000_000;

    /// A fake host: it records the tmux calls and answers the idle rule as set.
    struct Fake {
        now: u64,
        idle: Result<Idle, String>,
        live: bool,
        tmux: RefCell<Vec<Vec<String>>>,
        ws_option: String,
        panes: String,
        pane_option: String,
        fail_send: bool,
        lock_held: bool,
        sessions_dir: Option<PathBuf>,
        left: Cell<u32>,
        idle_bounds: RefCell<Vec<u32>>,
        lock_waits: RefCell<Vec<u32>>,
        /// The time that the text call takes; one past its bound is stopped at the bound and fails.
        text_cost_ms: u32,
        /// The bound of each text call, and the time left when the Enter call starts.
        text_bounds: RefCell<Vec<u32>>,
        left_at_enter: Cell<Option<u32>>,
    }

    impl Fake {
        fn good() -> Fake {
            Fake {
                now: T0,
                idle: Ok(Idle::Idle),
                live: true,
                tmux: RefCell::default(),
                ws_option: format!("{ID}\n"),
                panes: format!("%1|kother222\n%3|{KEY}\n"),
                pane_option: String::new(),
                fail_send: false,
                lock_held: false,
                sessions_dir: Some(PathBuf::from("/c/sessions")),
                left: Cell::new(u32::MAX),
                idle_bounds: RefCell::default(),
                lock_waits: RefCell::default(),
                text_cost_ms: 0,
                text_bounds: RefCell::default(),
                left_at_enter: Cell::new(None),
            }
        }

        fn sent(&self) -> Vec<String> {
            self.tmux
                .borrow()
                .iter()
                .filter(|a| a.contains(&"send-keys".to_string()))
                .map(|a| a[a.iter().position(|x| x == "send-keys").unwrap()..].join(" "))
                .collect()
        }
    }

    impl WakeSys for Fake {
        fn now_ms(&self) -> u64 {
            self.now
        }
        fn lock(&self, _: &str, wait_ms: u32) -> Result<Option<Held>, String> {
            self.lock_waits.borrow_mut().push(wait_ms);
            Ok((!self.lock_held).then(|| Box::new(()) as Held))
        }
        fn idle(&self, _: &str, bound_ms: u32) -> Result<Idle, String> {
            self.idle_bounds.borrow_mut().push(bound_ms);
            self.idle.clone()
        }
        fn left_ms(&self) -> u32 {
            self.left.get()
        }
        fn live(&self, _: &str) -> bool {
            self.live
        }
        fn tmux_reserving(&self, args: &[String], reserve_ms: u32) -> Result<String, String> {
            if args.iter().any(|a| a == "-l") {
                let bound = tmux_bound_ms(self.left.get(), reserve_ms);
                self.text_bounds.borrow_mut().push(bound);
                let spent = self.text_cost_ms.min(bound);
                self.left.set(self.left.get().saturating_sub(spent));
                if self.text_cost_ms > bound {
                    return Err("tmux stopped at its bound".into());
                }
            }
            self.tmux(args)
        }
        fn tmux(&self, args: &[String]) -> Result<String, String> {
            self.tmux.borrow_mut().push(args.to_vec());
            let has = |w: &str| args.iter().any(|a| a == w);
            if has("Enter") {
                self.left_at_enter.set(Some(self.left.get()));
            }
            if self.fail_send && has("send-keys") {
                return Err("no space for the text".into());
            }
            Ok(if has("list-panes") {
                self.panes.clone()
            } else if has("-p") && has("show-options") {
                // An empty `pane_option` answers with the key of the pane that `-t` names.
                let id = &args[args.iter().position(|a| a == "-t").unwrap() + 1];
                let own =
                    self.panes.lines().find_map(|l| l.split_once('|').filter(|(p, _)| p == id)).map_or(String::new(), |(_, k)| format!("{k}\n"));
                if self.pane_option.is_empty() {
                    own
                } else {
                    self.pane_option.clone()
                }
            } else if has("show-options") {
                self.ws_option.clone()
            } else {
                String::new()
            })
        }
        fn zygo(&self) -> String {
            "/bin/zygo".into()
        }
        fn sessions_dir(&self) -> Option<PathBuf> {
            self.sessions_dir.clone()
        }
        fn mail_section(&self) -> Result<Option<String>, String> {
            Ok(None)
        }
    }

    /// A temporary folder that goes with the value.
    struct Guard(PathBuf);

    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Dir {
        _guard: Guard,
        root: PathBuf,
    }

    /// A workspace folder with the maildir of `KEY` and the record of an idle pane member in session `s1`.
    fn setup() -> (Dir, Workspace) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root =
            std::env::temp_dir().join(format!("zygo-mail-wake-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        fs::create_dir_all(root.join(ID).join("mail").join(KEY)).unwrap();
        let mut ws = Workspace { id: ID.into(), name: "app".into(), tmux_session: "zygo-app".into(), ..Workspace::default() };
        ws.members.insert(KEY.into(), Record { zygo_session: Some("s1".into()), ..Record::default() });
        (Dir { _guard: Guard(root.clone()), root }, ws)
    }

    fn paths(d: &Dir) -> Paths<'_> {
        Paths { root: &d.root, id: ID }
    }

    const GAP: u64 = 30_000;

    fn errors(d: &Dir) -> String {
        fs::read_to_string(d.root.join(ID).join("errors.log")).unwrap_or_default()
    }

    #[test]
    fn handoff_owner_blocks_wake_until_expiry() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.sessions_dir = Some(d.root.join("sessions"));
        let session = d.root.join("sessions").join("s1");
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("handoff-owner"), format!(r#"{{"expiry":{},"old_id":"s1","nonce":"n"}}"#, T0 / 1000 + 90)).unwrap();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Busy);
        assert!(f.sent().is_empty());
        assert!(!d.root.join(ID).join("mail").join(KEY).join(WAKE_FILE).exists());
        f.now += 90_000;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
    }

    #[test]
    fn an_idle_member_is_woken_and_wake_json_is_written() {
        let (d, ws) = setup();
        let f = Fake::good();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
        assert_eq!(f.sent(), [format!("send-keys -t %3 -l -- {WAKE_TEXT}"), "send-keys -t %3 Enter".to_string()]);
        let text = fs::read_to_string(d.root.join(ID).join("mail").join(KEY).join(WAKE_FILE)).unwrap();
        assert_eq!(text, r#"{"woken_at":"2023-11-14T22:13:20.000Z"}"#);
        assert!(errors(&d).is_empty());
    }

    #[test]
    fn busy_and_the_quiet_window_type_nothing() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.idle = Ok(Idle::Busy);
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Busy);
        f.idle = Ok(Idle::Quiet(7000));
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Quiet(Duration::from_secs(7)));
        assert!(f.tmux.borrow().is_empty());
    }

    /// A host with no idle rules gives an error: no key is typed (`probe.idle` premise).
    #[test]
    fn an_idle_error_types_no_keys() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.idle = Err("no idle probe".into());
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Failed("idle: no idle probe".into()));
        assert!(f.tmux.borrow().is_empty());
        assert!(errors(&d).contains("mail wake kelena222: idle: no idle probe"), "{}", errors(&d));
    }

    #[test]
    fn a_quiet_member_is_deferred_by_the_rest_of_the_window_plus_one_second() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.idle = Ok(Idle::Quiet(7000));
        let out = wake_all(&f, &paths(&d), &ws, &[KEY.to_string()]);
        assert_eq!(out, vec![(KEY.to_string(), Outcome::Deferred(Duration::from_secs(8)))]);
        let calls = f.tmux.borrow();
        assert_eq!(calls.len(), 1, "{calls:?}");
        let c = &calls[0];
        assert_eq!(&c[..3], ["-u", "run-shell", "-b"]);
        assert_eq!(
            c[3],
            "sleep 8; printf '%s' '{\"try\":2}' | ZYGO_SESSION_DIR='/c/sessions/s1' '/bin/zygo' hook workspace --agent claude-code --event mail-wake >/dev/null 2>&1"
        );
    }

    #[test]
    fn the_gap_skips_a_second_wake_and_defers_to_its_end() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
        f.now = T0 + 12_000;
        f.tmux.borrow_mut().clear();
        let out = wake_all(&f, &paths(&d), &ws, &[KEY.to_string()]);
        // 18 s of the gap left, rounded up, plus 1 s.
        assert_eq!(out, vec![(KEY.to_string(), Outcome::Deferred(Duration::from_secs(19)))]);
        assert!(f.sent().is_empty());
        f.now = T0 + 31_000;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
    }

    #[test]
    fn a_direct_member_a_dead_launcher_and_a_missing_maildir_are_skipped() {
        let (d, mut ws) = setup();
        let mut f = Fake::good();
        f.live = false;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::NotLive);
        f.live = true;
        ws.members.get_mut(KEY).unwrap().direct = true;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::NoPane);
        ws.members.get_mut(KEY).unwrap().direct = false;
        fs::remove_dir_all(d.root.join(ID).join("mail").join(KEY)).unwrap();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::NotLive);
        assert!(!d.root.join(ID).join("mail").join(KEY).exists());
        assert!(f.tmux.borrow().is_empty());
        assert!(errors(&d).is_empty());
    }

    #[test]
    fn a_member_with_events_off_is_busy() {
        let (d, mut ws) = setup();
        ws.members.get_mut(KEY).unwrap().launch = Some(crate::store::Launch { events_off: true });
        assert_eq!(wake(&Fake::good(), &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Busy);
    }

    #[test]
    fn the_pane_checks_stop_a_wake_with_a_mismatch() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.ws_option = "ffffffffffffffff\n".into();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Mismatch);
        let mut f = Fake::good();
        f.panes = format!("%3|{KEY}\n%4|{KEY}\n");
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Mismatch);
        let mut f = Fake::good();
        f.pane_option = "kother222\n".into();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Mismatch);
        let mut f = Fake::good();
        f.panes = "%1|kother222\n".into();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::NoPane);
        assert!(f.sent().is_empty());
    }

    #[test]
    fn a_failed_send_is_logged_and_leaves_no_wake_json() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.fail_send = true;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Failed("no space for the text".into()));
        assert!(!d.root.join(ID).join("mail").join(KEY).join(WAKE_FILE).exists());
        assert_eq!(errors(&d), "1700000000 mail wake kelena222: no space for the text\n");
    }

    #[test]
    fn the_socket_of_the_workspace_goes_to_every_tmux_call() {
        let (d, mut ws) = setup();
        ws.tmux_socket = Some(PathBuf::from("/run/ws.sock"));
        let f = Fake::good();
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
        assert!(f.tmux.borrow().iter().all(|a| a[..3] == ["-S", "/run/ws.sock", "-u"]), "{:?}", f.tmux.borrow());
    }

    #[test]
    fn the_deferred_command_refuses_an_unsafe_path_and_doubles_hashes() {
        let two = Duration::from_millis(1500);
        assert_eq!(deferred_command("/b'in/zygo", "/s/d", two, 2), None);
        assert_eq!(deferred_command("/bin/zygo", "/s/$d", two, 2), None);
        let c = deferred_command("/bin/zy#go", "/s/d", two, 3).unwrap();
        assert!(c.starts_with("sleep 2; ") && c.contains("'{\"try\":3}'") && c.contains("'/bin/zy##go'"), "{c}");
    }

    #[test]
    fn an_invalid_key_builds_no_path_and_calls_nothing() {
        let (d, ws) = setup();
        let f = Fake::good();
        for bad in ["", "../x", "kelena222/..", "k\u{0}x", "kelena 222"] {
            assert_eq!(wake(&f, &paths(&d), &ws, bad, GAP, SENDER), Outcome::NotLive, "{bad:?}");
        }
        assert!(f.tmux.borrow().is_empty());
        assert!(errors(&d).is_empty());
    }

    #[test]
    fn a_held_wake_lock_fails_with_one_line_and_types_nothing() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.lock_held = true;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Failed("wake.lock not taken".into()));
        assert!(f.tmux.borrow().is_empty());
        assert_eq!(errors(&d), "1700000000 mail wake kelena222: wake.lock not taken\n");
        assert!(!d.root.join(ID).join("mail").join(KEY).join(WAKE_FILE).exists());
    }

    #[test]
    fn each_target_of_wake_all_is_woken_once() {
        const BOB: &str = "kbob22222";
        let (d, mut ws) = setup();
        fs::create_dir_all(d.root.join(ID).join("mail").join(BOB)).unwrap();
        ws.members.insert(BOB.into(), Record { zygo_session: Some("s2".into()), ..Record::default() });
        let mut f = Fake::good();
        f.panes = format!("%3|{KEY}\n%4|{BOB}\n");
        let out = wake_all(&f, &paths(&d), &ws, &[KEY.to_string(), BOB.to_string()]);
        assert_eq!(out, vec![(KEY.to_string(), Outcome::Woken), (BOB.to_string(), Outcome::Woken)]);
        // One text and one Enter for each target, in the order of the keys.
        assert_eq!(
            f.sent(),
            [
                format!("send-keys -t %3 -l -- {WAKE_TEXT}"),
                "send-keys -t %3 Enter".to_string(),
                format!("send-keys -t %4 -l -- {WAKE_TEXT}"),
                "send-keys -t %4 Enter".to_string()
            ]
        );
        // No keys: no wake and no call.
        let f = Fake::good();
        assert!(wake_all(&f, &paths(&d), &ws, &[]).is_empty());
        assert!(after_send(&f, &paths(&d), &[]).is_empty());
        assert!(f.tmux.borrow().is_empty());
    }

    #[test]
    fn a_workspace_that_is_missing_gives_no_wake_after_a_send() {
        let (d, _) = setup();
        let f = Fake::good();
        assert!(after_send(&f, &paths(&d), &[KEY.to_string()]).is_empty());
        assert!(f.tmux.borrow().is_empty());
    }

    #[test]
    fn the_gap_keeps_the_fraction_of_a_second() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.now = T0 + 500;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
        let text = fs::read_to_string(d.root.join(ID).join("mail").join(KEY).join(WAKE_FILE)).unwrap();
        assert_eq!(text, r#"{"woken_at":"2023-11-14T22:13:20.500Z"}"#);
        // 29.999 s after the wake: inside the gap; 30 s after: outside. Whole seconds would give 20.000 and a wake.
        f.now = T0 + 500 + 29_999;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Gap);
        f.now = T0 + 500 + 30_000;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
    }

    #[test]
    fn a_deferral_that_cannot_be_queued_fails_with_one_line() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.idle = Ok(Idle::Quiet(5000));
        f.sessions_dir = None;
        let out = wake_all(&f, &paths(&d), &ws, &[KEY.to_string()]);
        assert_eq!(out, vec![(KEY.to_string(), Outcome::Failed("the host gives no sessions folder".into()))]);
        assert_eq!(errors(&d), "1700000000 mail wake kelena222: deferral not queued: the host gives no sessions folder\n");
        // A gap with no readable `wake.json` gives the shortest retry, 1 s.
        let f = Fake::good();
        assert_eq!(settle(&f, &paths(&d), &ws, KEY, Outcome::Gap, GAP, 1), Outcome::Deferred(Duration::from_secs(1)));
    }

    fn run_shell(f: &Fake) -> Vec<String> {
        f.tmux.borrow().iter().filter(|a| a.contains(&"run-shell".to_string())).map(|a| a.last().unwrap().clone()).collect()
    }

    /// A quiet or gap outcome below `MAX_TRIES` queues the next try; at `MAX_TRIES` it queues none and writes one line.
    #[test]
    fn a_try_below_the_last_queues_the_next_and_the_last_queues_none() {
        for n in 1..MAX_TRIES {
            let (d, ws) = setup();
            let mut f = Fake::good();
            f.idle = Ok(Idle::Quiet(2000));
            assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Try(n)), Outcome::Deferred(Duration::from_secs(3)), "try {n}");
            let queued = run_shell(&f);
            assert_eq!(queued.len(), 1);
            assert!(queued[0].starts_with(&format!("sleep 3; printf '%s' '{{\"try\":{}}}'", n + 1)), "{queued:?}");
            assert!(errors(&d).is_empty());
        }
        for idle_gap in [false, true] {
            let (d, ws) = setup();
            let mut f = Fake::good();
            if idle_gap {
                assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, SENDER), Outcome::Woken);
                f.now = T0 + 5_000;
            } else {
                f.idle = Ok(Idle::Quiet(2000));
            }
            f.tmux.borrow_mut().clear();
            let out = wake_own(&f, &paths(&d), &ws, KEY, Own::Try(MAX_TRIES));
            assert_eq!(out.word(), if idle_gap { "gap" } else { "quiet" });
            assert!(run_shell(&f).is_empty());
            let log = errors(&d);
            assert_eq!(log.lines().count(), 1, "{log}");
            assert!(log.contains("try 4 of 4 met the quiet window or wake_gap; no retry left"), "{log}");
        }
    }

    #[test]
    fn queue_queues_try_one_with_no_delay_and_checks_nothing_else() {
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.idle = Ok(Idle::Busy);
        assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Queue), Outcome::Deferred(Duration::ZERO));
        let queued = run_shell(&f);
        assert_eq!(queued.len(), 1);
        assert!(queued[0].starts_with("sleep 0; printf '%s' '{\"try\":1}'"), "{queued:?}");
        assert!(f.idle_bounds.borrow().is_empty() && f.sent().is_empty());
        f.live = false;
        assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Queue).word(), "not-live");
        f.live = true;
        f.sessions_dir = None;
        assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Queue).word(), "failed");
        assert_eq!(wake_own(&f, &paths(&d), &ws, "../x", Own::Queue).word(), "not-live");
    }

    #[test]
    fn the_own_wake_uses_the_hook_bounds_cut_to_the_budget() {
        let (d, ws) = setup();
        let f = Fake::good();
        assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Try(1)), Outcome::Woken);
        assert_eq!((f.idle_bounds.borrow().clone(), f.lock_waits.borrow().clone()), (vec![1000], vec![1000]));
        let (d, ws) = setup();
        let f = Fake::good();
        f.left.set(700);
        assert_eq!(wake_own(&f, &paths(&d), &ws, KEY, Own::Try(1)).word(), "failed");
        // Both waits were cut to the time left; the budget left no room for the text and the Enter: nothing typed.
        assert_eq!((f.idle_bounds.borrow().clone(), f.lock_waits.borrow().clone()), (vec![700], vec![700]));
        assert!(f.sent().is_empty());
        assert!(errors(&d).contains("call budget spent"), "{}", errors(&d));
        // The sender keeps its own, longer bounds.
        let (d, ws) = setup();
        let f = Fake::good();
        wake_all(&f, &paths(&d), &ws, &[KEY.to_string()]);
        assert_eq!((f.idle_bounds.borrow().clone(), f.lock_waits.borrow().clone()), (vec![2000], vec![10_000]));
    }

    #[test]
    fn a_slow_text_call_never_leaves_the_enter_without_its_floor() {
        // A text call that fits its bound: the Enter follows with at least its floor left.
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.left.set(1500);
        f.text_cost_ms = 900;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, HOOK), Outcome::Woken);
        assert_eq!(f.text_bounds.borrow().clone(), vec![1500 - TMUX_FLOOR_MS]);
        assert!(f.left_at_enter.get().unwrap() >= TMUX_FLOOR_MS, "{:?}", f.left_at_enter.get());
        assert_eq!(f.sent().len(), 2);
        // A text call that would take all the budget is stopped with the Enter's floor kept; the floor holds.
        let (d, ws) = setup();
        let mut f = Fake::good();
        f.left.set(1500);
        f.text_cost_ms = 60_000;
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, HOOK).word(), "failed");
        assert_eq!(f.left.get(), TMUX_FLOOR_MS);
        // Not enough time for both: nothing is typed.
        let (d, ws) = setup();
        let f = Fake::good();
        f.left.set(SEND_MIN_MS - 1);
        assert_eq!(wake(&f, &paths(&d), &ws, KEY, GAP, HOOK).word(), "failed");
        assert!(f.sent().is_empty());
    }

    #[test]
    fn the_own_budget_is_the_smaller_of_the_given_time_less_the_start_and_the_own_budget() {
        assert_eq!(own_budget_ms(None), OWN_BUDGET_MS);
        assert_eq!(own_budget_ms(Some(3500)), OWN_BUDGET_MS);
        assert_eq!(own_budget_ms(Some(2000)), 2000 - START_MARGIN_MS);
        assert_eq!(own_budget_ms(Some(100)), 0);
    }

    #[test]
    fn the_try_text_is_one_to_the_last_or_queue() {
        assert_eq!(Own::parse("queue"), Some(Own::Queue));
        assert_eq!(Own::parse("1"), Some(Own::Try(1)));
        assert_eq!(Own::parse("4"), Some(Own::Try(MAX_TRIES)));
        for bad in ["0", "5", "", "-1", "+1", "01x", "Queue", "256", "1 "] {
            assert_eq!(Own::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_outcome_has_its_word() {
        let d = Duration::ZERO;
        let words = [
            (Outcome::Woken, "woken"),
            (Outcome::Busy, "busy"),
            (Outcome::Gap, "gap"),
            (Outcome::Quiet(d), "quiet"),
            (Outcome::NoPane, "no-pane"),
            (Outcome::Mismatch, "no-pane"),
            (Outcome::NotLive, "not-live"),
            (Outcome::Deferred(d), "deferred"),
            (Outcome::Failed("x".into()), "failed"),
        ];
        for (o, w) in words {
            assert_eq!(o.word(), w);
        }
    }

    #[test]
    fn utc_times_parse_to_ms() {
        assert_eq!(parse_utc_ms("2023-11-14T22:13:20Z"), Some(T0));
        assert_eq!(parse_utc_ms("2023-11-14T22:13:20.250Z"), Some(T0 + 250));
        assert_eq!(parse_utc_ms("2023-11-14T22:13:20.123456789+00:00"), Some(T0 + 123));
        assert_eq!(parse_utc_ms("2023-11-14T22:13:20+01:00"), None);
        assert_eq!(parse_utc_ms("2023-13-14T22:13:20Z"), None);
        assert_eq!(parse_utc_ms("yesterday"), None);
    }
}
