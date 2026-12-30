//! The member wrapper of `zygo ws run` (W§8.2 steps 4, 5 and 7): the member record at the start and at the exit of
//! the agent, the pre-assigned session id, the exit classification and the exit lines. The hand start of `zygo claude`
//! and `zygo opencode` in a workspace pane (W§8.4) uses the same wrapper.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zygo_config::repo_def::Pin;
use zygo_config::Merged;
use zygo_core::client::ResumeKind;
use zygo_core::ids::valid_member_name;
use zygo_core::paths::Paths;
use zygo_core::session_dir::{write_atomic, SessionDir};
use zygo_core::session_view::Member;
use zygo_core::Agent;
use zygo_launch::client::adapter_for;
use zygo_launch::env::Env;
use zygo_launch::launcher::{resume_argv, AgentSession, LaunchOutcome, NotMember, StopLaunch};
use zygo_launch::{AgentAdapter, ChildSpec, LaunchCtx, LaunchOpts, Launcher, PluginDelivery, PluginRequest, Preflight, ResumeCtx, Resumed};
use zygo_proxy::client::{SessionClient, SessionSettings};
use zygo_proxy::session::SessionConfig;
use zygo_workspace::identity::{valid_name, valid_ws_id};
use zygo_workspace::mux::{self, check_path, Multiplexer, Mux, UNSAFE_PATH_MESSAGE};
use zygo_workspace::state::{valid_session_id, MemberRecord, MemberState, Pending, Phase, StateError, Store, Workspace};
use zygo_workspace::{admin, args};
use zygo_workspace::{repair, snapshot, up};

use super::client::shim_for;
use super::{print_err, tmux_program};

/// A resume that fails with a non-zero code in less than this time from the agent's spawn failed fast (W§8.2 step 7).
const FAST_FAIL: Duration = Duration::from_secs(10);

/// The `lock` wait of the member wrapper's writes (W§7.3: launchers and the member wrapper 5 s).
const WRAPPER_WAIT: Duration = Duration::from_secs(5);

/// The line of a hand start whose server URL holds user info (AU98).
const AU98_LINE: &str = "zygo: --server holds user info; this agent is not saved by the workspace";

/// The head of the line of a hand start that goes on as a v1 launch (W§8.4).
const NOT_SAVED: &str = "zygo: this agent is not saved by the workspace: ";

/// The member of one wrapped launch: its workspace, its pane key, its state and its saved launch as typed (D1).
/// `hand` is `Some` for a hand start (W§8.4, M3 D1): its callback may create or replace the record of the key. `ws
/// run` passes `None`: its callback writes only a record that exists.
pub struct MemberCtx {
    pub ws_id: String,
    pub pane: String,
    pub store: Store,
    pub launch: zygo_workspace::state::Launch,
    pub hand: Option<HandJoin>,
    /// The member name of the marker (M§6, M§9a): `--name`, else the kept record's valid name; none for no name.
    pub name: Option<String>,
}

/// What the callback of a hand start needs (M3 D1): the launch's own session argument (AU94) and the `--name` value
/// (M§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandJoin {
    pub own_session: Option<String>,
    pub name: Option<String>,
    /// The marker name chosen before the lock (`MemberCtx.name`); the locked write gives the record the same name
    /// (AU58; ML-7 review round 1, F4).
    pub marker: Option<String>,
    /// The marker is the derived name of a wrapped launch (auto-tmux M4): a name that was taken meanwhile is left out,
    /// and stops nothing.
    pub derived: bool,
    /// The launch resumes this listed agent session and takes its earlier name; the flag is its `name_derived`.
    pub resume: Option<(String, bool)>,
}

use zygo_workspace::{enlist, mail};

/// The pane option of an auto-wrapped window that holds the derived member name that its launcher chose.
pub(crate) const NAME_OPTION: &str = "@zygo-name";

/// The line of a `--name` outside a pane of a workspace (M§6).
const NAME_NEEDS_PANE: &str = "zygo: --name needs a pane of a workspace; nothing started";

/// The line of a `--name` value that fails `valid_member_name` (M§6).
fn bad_name_line(n: &str) -> String {
    format!("zygo: bad --name value `{}`: use ^[a-z][a-z0-9-]{{0,31}}$, not all, cli, zygo or a pane key", zygo_core::esc(n))
}

/// The line of a `--name` value that the member of pane `key` holds (M§6).
fn name_taken_line(n: &str, key: &str) -> String {
    format!("zygo: name {n} belongs to pane {key}; nothing started")
}

/// The refusal of the start write of a hand start: the reason of the not-saved line (a v1 launch), or the line of a
/// launch that stops (`StopLaunch`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HandErr {
    NotSaved(String),
    Stop(String),
}

/// The member wrapper (W§8.2 steps 4, 5 and 7): marks the launch as a member (AU102), pre-assigns a Claude Code
/// session id (W§8.3, D2), writes the member record from the session callback (AU92, D3), runs the launch, then
/// writes the exit record (D5) and prints the exit lines (D7). It does not touch any signal handling (D13). The
/// outcome is returned unchanged, so the agent's exit code stays. The exit class is the value of its one `classify`
/// call (WS§6.1).
pub(crate) fn run_classified(adapter: &dyn AgentAdapter, mut opts: LaunchOpts, m: &MemberCtx) -> (LaunchOutcome, Exit) {
    let kind = adapter.agent();
    let mut saved_launch = m.launch.clone();
    if kind == super::client::opencode::this_client() {
        let original = opts.args.clone();
        super::client::opencode::normalize_resume(&mut opts.args);
        if opts.args != original {
            saved_launch.args = opts.args.clone();
        }
    }
    // Hand starts already resolved their arguments; an agent session supplied by ws run is already a native ID.
    if m.hand.is_none()
        && opts.agent_session.is_none()
        && let Ok(Some(ws)) = m.store.read()
    {
        let original = opts.args.clone();
        let confirmed = zygo_workspace::selection::effective(kind, &opts.args).1.is_some_and(|id| {
            ws.identities.iter().any(|identity| identity.kind == kind && identity.agent_session == id)
                || ws.members.get(&m.pane).is_some_and(|member| member.launch.kind == kind && member.agent_session.as_deref() == Some(&id))
        });
        if !confirmed && let Err(line) = super::client::resolve_selection(&ws, kind, &mut opts.args) {
            print_err(&format!("{line}\n"));
            return (LaunchOutcome { code: 2, signal: None, spawned: false, received: false, ran: None }, Exit::NotStarted);
        }
        if opts.args != original {
            saved_launch.args = opts.args.clone();
        }
    }
    let (resuming, argument, fork) = zygo_workspace::selection::effective(kind, &opts.args);
    let selected = if fork {
        None
    } else if resuming {
        argument
    } else {
        match &opts.agent_session {
            Some(AgentSession::Resume(id)) => Some(id.clone()),
            _ => None,
        }
    };
    let explicit = m.hand.as_ref().and_then(|h| h.name.clone());
    let name = explicit
        .clone()
        .or_else(|| {
            selected.as_deref().and_then(|id| {
                m.store.read().ok().flatten().and_then(|ws| zygo_workspace::selection::saved(&ws, kind, id).ok().flatten()).map(|i| i.name)
            })
        })
        .or_else(|| m.name.clone());
    opts.member = Some(Member { ws_id: m.ws_id.clone(), pane: m.pane.clone(), name, ..Default::default() });
    opts.enlist_name = m.hand.as_ref().and_then(|h| h.name.clone());
    // R§7.4 "The repository of a member launch" (FX-39 R1): every definition step of a member launch runs at the main
    // worktree of its workspace. A state read that fails, or a record with no main worktree, leaves it none: a launch
    // with a pin then stops with the not-read line.
    opts.definition_root = m.store.read().ok().flatten().map(|w| w.main_root).filter(|r| !r.as_os_str().is_empty());
    if opts.agent_session.is_none() && kind.spec().resume == ResumeKind::Preassign && !adapter.has_session_arg(&opts.args) {
        opts.agent_session = Some(AgentSession::Preassign(new_session_uuid()));
    }
    let pre = match &opts.agent_session {
        Some(AgentSession::Preassign(id)) => Some(id.clone()),
        _ => None,
    };
    let resumed = match &opts.agent_session {
        Some(AgentSession::Resume(id)) => Some(id.clone()),
        _ => None,
    };
    let config_dir = effective_config_dir(kind, &opts.env, &opts.cwd);
    // The config dir of the printed resume command (AU61, PW16).
    let shown_dir = config_dir.clone();
    // The zygo session of this start, set only when the callback's record write gave a state (D3, D5).
    let seen: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    // A hand start: the record of the key before the callback's write, or none (review round 2, finding 5).
    let previous: Arc<Mutex<Option<MemberRecord>>> = Arc::new(Mutex::new(None));
    // The record as the callback's write left it (review round 3, findings 7 and 12).
    let written: Arc<Mutex<Option<MemberRecord>>> = Arc::new(Mutex::new(None));
    let paths = opts.paths.clone();
    let pin_out: Arc<Mutex<Option<Pin>>> = Arc::new(Mutex::new(None));
    opts.definition_out = Some(pin_out.clone());
    let cb = Callback {
        paths: opts.paths.clone(),
        ws_id: m.ws_id.clone(),
        pane: m.pane.clone(),
        store: m.store.clone(),
        launch: saved_launch,
        hand: m.hand.clone(),
        selected,
        pre,
        config_dir,
        seen: seen.clone(),
        previous: previous.clone(),
        written: written.clone(),
        pin_out,
    };
    opts.on_session = Some(Box::new(move |sd, session, program, _member, env| cb.run(sd, session, program, env)));
    gate("launch");
    let o = launch(adapter, opts);
    gate("returned");
    let exit = classify(&o, resumed.is_some());
    let session = seen.lock().unwrap_or_else(|e| e.into_inner()).take();
    let wrote = session.is_some();
    let written = written.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut kept = None;
    let mut after_exit = None;
    if let Some(session) = session {
        let pane = m.pane.clone();
        let retired = if exit != Exit::NotStarted {
            match mail::retire(&m.store, &pane, &session) {
                Ok(()) => true,
                Err(e) => {
                    print_err(&format!("zygo: could not retire mail of pane {}: {}\n", pane, zygo_core::esc(&e.to_string())));
                    false
                }
            }
        } else {
            true
        };
        let previous = previous.lock().unwrap_or_else(|e| e.into_inner()).take();
        let r = m.store.update_existing(WRAPPER_WAIT, &mut |ws| {
            if !retired {
                anyhow::bail!("mail retirement failed");
            }
            // Review round 2, finding 5; round 3, finding 12: a hand start whose agent never started puts the record
            // of the key back when nothing else wrote it since.
            if m.hand.is_some() && exit == Exit::NotStarted {
                let Some(w) = &written else { anyhow::bail!("unchanged") };
                if !undo_start(ws, &pane, w, previous.clone()) {
                    anyhow::bail!("unchanged");
                }
                return Ok(());
            }
            let Some(rec) = ws.members.get_mut(&pane) else { anyhow::bail!("no member record for pane {pane}") };
            if !record_exit(rec, &session, exit) {
                anyhow::bail!("unchanged");
            }
            Ok(())
        });
        match r {
            Ok(Some(ws)) => {
                // M§5 P1 (FX-13): the undo of a hand start that dropped the record removes its maildir, under
                // mail/lock and the state read there.
                if !ws.members.contains_key(&m.pane)
                    && let Err(e) = zygo_workspace::mail::remove_maildir(&m.store, &m.pane, zygo_workspace::mail::MAIL_LOCK_WAIT)
                {
                    print_err(&format!("zygo: mail of pane {} not removed: {}\n", m.pane, zygo_core::esc(&e.to_string())));
                }
                after_exit = ws.members.get(&m.pane).cloned();
                kept = after_exit.as_ref().and_then(|r| r.agent_session.clone());
                // W§7.3 writer check, then the snapshot at agent exit (W§7.4, PW6 option A).
                after_write(&paths, &ws, &m.ws_id);
                agent_snapshot(&paths, &ws, &m.ws_id);
            }
            Ok(None) | Err(StateError::Refused(_)) => {}
            Err(e) => print_err(&format!("zygo: could not save the exit record of pane {}: {}\n", m.pane, zygo_core::esc(&e.to_string()))),
        }
    }
    // Review round 2, finding 4: a hand start prints the exit lines only when its callback wrote the member record;
    // `ws run` prints them as W§8.2 step 7 says, also for a launch that ends before its callback.
    // Review round 3, finding 7: the resume command is made from the record as it is after the exit write, else as the
    // start write left it (a hand resume keeps the saved launch), else from the launch of this member.
    if wrote || m.hand.is_none() {
        let rec = after_exit.or(written).unwrap_or_else(|| {
            let mut r = MemberRecord::new(m.launch.kind);
            r.launch = m.launch.clone();
            r
        });
        for l in exit_lines(&rec, &o, exit, resumed.as_deref(), kept.as_deref(), shown_dir.as_deref()) {
            print_err(&format!("{l}\n"));
        }
    }
    (o, exit)
}

/// The one call of `Launcher::run` (K§10; phase 5 D35): the v1 launch and the member launch both start here, and only
/// here starts the background check of zygo's own releases ([`zygo_launch::update_check::spawn`]), with the client
/// checks of the user config ([`zygo_launch::update_check::client_checks`], K§6.5.4 "Check"). Its log lines go
/// to the session log of this launch while the launch runs; a line before the session directory exists or after the
/// launch is dropped.
fn launch(adapter: &dyn AgentAdapter, mut opts: LaunchOpts) -> LaunchOutcome {
    let slot: Arc<Mutex<Option<SessionDir>>> = Arc::default();
    opts.on_session = Some(fill_slot(slot.clone(), opts.on_session.take()));
    if let Some(c) = update_check_of(&opts.paths, &opts.env, slot.clone()) {
        zygo_launch::update_check::spawn(c);
    }
    // K§6.5.5, phase 5 D52 (e): the exit line of a zygo update uses the one version compare.
    opts.newer = Some(crate::cmd::update::newer);
    let o = Launcher::run(adapter, opts);
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    o
}

/// A session callback that puts the session directory in `slot`, then runs `inner` (if any) and gives its result.
fn fill_slot(slot: Arc<Mutex<Option<SessionDir>>>, inner: Option<zygo_launch::launcher::SessionCallback>) -> zygo_launch::launcher::SessionCallback {
    Box::new(move |sd, session, program, member, env| {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(sd.clone());
        match inner {
            Some(f) => f(sd, session, program, member, env),
            None => Ok(()),
        }
    })
}

/// The background check of a launch with `paths` and the launch environment `env`, or `None` when the user config
/// does not load (the launch reports it). Under `test-hooks` a launch environment with no `ZYGO_RELEASE_BASE` starts
/// no check, so no test reaches the release server (D35).
fn update_check_of(paths: &Paths, env: &Env, slot: Arc<Mutex<Option<SessionDir>>>) -> Option<zygo_launch::update_check::Check> {
    use zygo_launch::update_check::{client_checks, enabled, release_base, Check};
    let env = |k: &str| env.get(k).map(OsStr::to_os_string);
    #[cfg(feature = "test-hooks")]
    env("ZYGO_RELEASE_BASE")?;
    let cfg = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).ok()?.config;
    let log = move |line: &str| {
        if let Some(sd) = slot.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            sd.append_log(line);
        }
    };
    Some(Check {
        cache_dir: paths.cache_dir.clone(),
        release_base: release_base(&env),
        enabled: enabled(cfg.update.check, &env),
        clients: client_checks(&cfg),
        log: Arc::new(log),
    })
}

/// [`run_classified`] with no exit class.
pub fn run_wrapped(adapter: &dyn AgentAdapter, opts: LaunchOpts, m: &MemberCtx) -> LaunchOutcome {
    run_classified(adapter, opts, m).0
}

/// What the session callback of one wrapped launch needs (D3).
struct Callback {
    paths: Paths,
    ws_id: String,
    pane: String,
    store: Store,
    launch: zygo_workspace::state::Launch,
    hand: Option<HandJoin>,
    selected: Option<String>,
    pre: Option<String>,
    config_dir: Option<PathBuf>,
    seen: Arc<Mutex<Option<String>>>,
    previous: Arc<Mutex<Option<MemberRecord>>>,
    written: Arc<Mutex<Option<MemberRecord>>>,
    /// R§7.4: the pin of this launch's default-branch read (`LaunchOpts.definition_out`).
    pin_out: Arc<Mutex<Option<Pin>>>,
}

impl Callback {
    /// D3: the member record write first; only when it gave a state, the results link (AU16), the saved overrides
    /// (W§8.2 step 4, AU11). The errors of the later steps are joined with `; `. For a hand start the write is
    /// [`Callback::hand_write`]; when it refuses or fails, the callback prints the not-saved line and returns
    /// `NotMember`, so the launch goes on as a v1 launch (W§8.4, AU34).
    fn run(self, sd: &SessionDir, session: &str, program: &Path, env: &Env) -> anyhow::Result<()> {
        // FIX-24 diff review round 3, finding 3: bare mode from the environment that the agent gets. `env` is the launch
        // environment after the §8.4 deny list of crates/zygo-launch/src/env.rs (`child_env`), as the launcher passes it
        // to the session callback; the launcher sets no CLAUDE_CODE_SIMPLE itself (crates/zygo-launch/src/launcher.rs, the
        // `set` list). The variable and its rule are the client's own (`ClientSpec::bare_env`, round 3, finding 1).
        let bare_env = self.launch.kind.spec().bare_env.is_some_and(|b| (b.is_on)(env.get(b.name).and_then(|v| v.to_str())));
        // D8: the saved path, not the link of the OpenCode program folder.
        let folder = self.paths.workspace_cache_dir().join(&self.ws_id).join("program");
        let recorded =
            if program.starts_with(&folder) { std::fs::read_link(program).unwrap_or_else(|_| program.to_path_buf()) } else { program.to_path_buf() };
        let start = Start {
            zygo_session: session.to_string(),
            agent_session: self.pre.clone(),
            started_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
            config_dir: self.config_dir.clone(),
            program: recorded,
            bare_env,
        };
        let pane = self.pane.clone();
        let launch = self.launch.clone();
        let sessions = self.paths.sessions_dir.clone();
        let pin = self.pin_out.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // W-C9 (FIX-32 B3): the line of a live launcher on the key, when the locked write below found one.
        let mut refused: Option<String> = None;
        let written = match &self.hand {
            None => enlist::start_write(&self.store, enlist::WAIT, |mail_held, changed| {
                if !mail_held {
                    return Err(StateError::Busy);
                }
                let before = self.store.read()?;
                if let Some(ws) = &before
                    && let Some(member) = ws.members.get(&pane)
                    && live_session(&sessions, member).is_none()
                    && let Some(owner) = enlist::owner(member)
                {
                    mail::retire_locked(&self.store, &pane, owner).map_err(StateError::Refused)?;
                }
                self.store.update_existing(WRAPPER_WAIT, &mut |ws| {
                    if before.as_ref().is_some_and(|old| !enlist::same_owners(old, ws)) {
                        *changed = true;
                        anyhow::bail!("workspace members changed during mail retirement");
                    }
                    let Some(rec) = ws.members.get_mut(&pane) else { anyhow::bail!("no member record for pane {pane}") };
                    // W-C9: never resume a conversation whose launcher is live; the live rule of the hand start (`conflict`).
                    if let Some(z) = live_session(&sessions, rec) {
                        let line = Conflict::Live { id: rec.agent_session.clone().unwrap_or(z) }.line(&pane);
                        refused = Some(line.clone());
                        anyhow::bail!(line);
                    }
                    record_start(rec, &launch, &start);
                    first_pin(rec, pin.as_ref());
                    if let Some(selected) = &self.selected
                        && zygo_workspace::selection::commit(ws, &pane, session, selected, None, false).is_none()
                    {
                        let line = "zygo: the selected session identity is already in use; nothing started".to_string();
                        refused = Some(line.clone());
                        anyhow::bail!(line);
                    }
                    Ok(())
                })
            }),
            Some(h) => match self.hand_write(&start, h, pin.as_ref()) {
                Ok(ws) => Ok(Some(ws)),
                Err(HandErr::Stop(line)) => {
                    print_err(&format!("{line}\n"));
                    return Err(anyhow::Error::new(StopLaunch(line)));
                }
                Err(HandErr::NotSaved(reason)) => {
                    let line = format!("{NOT_SAVED}{reason}");
                    print_err(&format!("{line}\n"));
                    // ML-7 review round 1, F1: `--name` asks for a named member or nothing.
                    if h.name.is_some() {
                        return Err(anyhow::Error::new(StopLaunch(line)));
                    }
                    return Err(anyhow::Error::new(NotMember(reason)));
                }
            },
        };
        let ws = match written {
            // W-C9: the record stays as it was and the launcher spawns no agent (`StopLaunch`).
            Err(StateError::Refused(_)) if refused.is_some() => {
                let line = refused.unwrap_or_default();
                print_err(&format!("{line}\n"));
                return Err(anyhow::Error::new(StopLaunch(line)));
            }
            Ok(Some(ws)) => ws,
            Ok(None) => anyhow::bail!("no workspace state for {}; no member record written", self.ws_id),
            // The record is gone (`ws forget-pane`): no member, so nothing to see (D3).
            Err(e @ StateError::Refused(_)) => anyhow::bail!("{e}"),
            Err(e) => {
                // W§8.2 step 4: the agent starts with no record of this start, so no live check sees it.
                print_err(&format!(
                    "zygo: could not record the launch of pane {}: {}; zygo cannot see this agent as live\n",
                    self.pane,
                    zygo_core::esc(&e.to_string())
                ));
                anyhow::bail!("{e}")
            }
        };
        *self.written.lock().unwrap_or_else(|e| e.into_inner()) = ws.members.get(&self.pane).cloned();
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(session.to_string());
        if let Some(selected) = &self.selected
            && let Err(err) = mail::restore(&self.store, &self.pane, session, self.launch.kind, selected)
        {
            if let Err(cleanup) = mail::retire(&self.store, &self.pane, session) {
                // Keep the owner record so a later retirement can retry the partial move.
                *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return Err(anyhow::anyhow!("{err}; could not clean up failed launch: {cleanup}"));
            }
            return Err(err);
        }
        let mut errors = Vec::new();
        if let Err(e) = results_link(&self.paths, &self.ws_id, &self.pane, sd) {
            errors.push(format!("results link: {e}"));
        }
        if let Some(ov) = ws.members.get(&self.pane).and_then(|r| r.overrides.clone()) {
            match serde_json::to_vec(&ov) {
                Ok(bytes) => {
                    if let Err(e) = write_atomic(&sd.overrides_json(), &bytes) {
                        errors.push(format!("overrides.json: {e}"));
                    }
                }
                Err(e) => errors.push(format!("overrides.json: {e}")),
            }
            let patch = SessionSettings {
                redaction_content: ov.get("redaction_content").and_then(serde_json::Value::as_bool),
                learn_capture: ov.get("learn_capture").and_then(serde_json::Value::as_bool),
            };
            if (patch.redaction_content.is_some() || patch.learn_capture.is_some())
                && !zygo_core::session_view::SessionView::load(sd).is_ok_and(|view| view.transport == zygo_core::Transport::LocalOnly)
            {
                let sent = SessionClient::from_session_dir(&sd.root).and_then(|c| c.set_settings(&patch));
                if let Err(e) = sent {
                    errors.push(format!("session settings: {e}"));
                }
            }
        }
        if self.hand.is_some()
            && let Some(name) = ws.members.get(&self.pane).and_then(MemberRecord::valid_name)
        {
            name_window(&ws, &self.pane, name);
        }
        // W§7.3 writer check, the test gate (D9), then the snapshot at agent start (W§7.4).
        after_write(&self.paths, &ws, &self.ws_id);
        gate("callback");
        agent_snapshot(&self.paths, &ws, &self.ws_id);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(anyhow::anyhow!(errors.join("; ")))
        }
    }

    /// The start write of a hand start (W§8.4, M3 D2): [`join`] under `lock` with the 5 s bound of launchers, so the
    /// phase, AU94 and W-C9 are checked again in the same lock. `Err` holds the reason of the not-saved line: the
    /// refusal of `join`, `no workspace state for <id>`, or `could not write the member record: <error>`. The write is
    /// [`hand_join`]: a marker name that another key holds under `lock` is `HandErr::Stop` with its line (M§6); then
    /// [`first_pin`] on the written record (R§7.4).
    fn hand_write(&self, start: &Start, h: &HandJoin, pin: Option<&Pin>) -> Result<Workspace, HandErr> {
        let sessions = self.paths.sessions_dir.clone();
        let live = |r: &MemberRecord| live_session(&sessions, r);
        let mut refused: Option<HandErr> = None;
        let mut previous: Option<MemberRecord> = None;
        let kind = self.launch.kind;
        let written = enlist::start_write(&self.store, enlist::WAIT, |mail_held, changed| {
            if !mail_held {
                return Err(StateError::Busy);
            }
            let before = self.store.read()?;
            if let Some(ws) = &before {
                for (key, member) in &ws.members {
                    if (key == &self.pane || member.direct)
                        && live(member).is_none()
                        && let Some(owner) = enlist::owner(member)
                    {
                        mail::retire_locked(&self.store, key, owner).map_err(StateError::Refused)?;
                    }
                }
            }
            // Only a saved, committed legacy conversation can own mail without a launch ID.
            let legacy = self
                .selected
                .as_deref()
                .and_then(|id| {
                    before.as_ref().map(|ws| {
                        ws.members
                            .iter()
                            .filter(|(key, member)| {
                                *key != &self.pane
                                    && member.state == MemberState::Ended
                                    && member.launch.kind == kind
                                    && member.agent_session.as_deref() == Some(id)
                                    && enlist::owner(member).is_none()
                                    && live(member).is_none()
                            })
                            .map(|(key, _)| key.clone())
                            .collect::<Vec<_>>()
                    })
                })
                .unwrap_or_default();
            let written = self.store.update_existing(WRAPPER_WAIT, &mut |ws| {
                if before.as_ref().is_some_and(|old| !enlist::same_owners(old, ws)) {
                    *changed = true;
                    anyhow::bail!("workspace members changed during mail retirement");
                }
                previous = ws.members.get(&self.pane).cloned();
                if let Some((own, _)) = &h.resume {
                    enlist::take_from_old(ws, kind, own, &self.pane, &|r| live(r).is_some());
                }
                hand_join(ws, &self.pane, &self.launch, start, h, &live).map_err(|e| {
                    let (HandErr::Stop(line) | HandErr::NotSaved(line)) = &e;
                    let err = anyhow::anyhow!(line.clone());
                    refused = Some(e);
                    err
                })?;
                if let Some(r) = ws.members.get_mut(&self.pane) {
                    if let Some((own, name_derived)) = &h.resume {
                        r.agent_session = Some(own.clone());
                        r.name_derived = *name_derived && r.name.is_some();
                    }
                    first_pin(r, pin);
                }
                if let Some(selected) = &self.selected
                    && zygo_workspace::selection::commit(ws, &self.pane, &start.zygo_session, selected, h.name.as_deref(), false).is_none()
                {
                    let line = "zygo: the selected session identity is already in use; nothing started".to_string();
                    refused = Some(HandErr::Stop(line.clone()));
                    anyhow::bail!(line);
                }
                Ok(())
            });
            if written.as_ref().is_ok_and(Option::is_some)
                && let Some(selected) = &self.selected
            {
                mail::transfer_legacy_locked(&self.store, &legacy, &self.pane, &start.zygo_session, kind, selected).map_err(StateError::Refused)?;
            }
            written
        });
        if written.as_ref().is_ok_and(Option::is_some) {
            *self.previous.lock().unwrap_or_else(|e| e.into_inner()) = previous;
        }
        match written {
            Ok(Some(ws)) => Ok(ws),
            Ok(None) => Err(HandErr::NotSaved(format!("no workspace state for {}", self.ws_id))),
            Err(StateError::Refused(_)) if refused.is_some() => Err(refused.unwrap_or(HandErr::NotSaved(String::new()))),
            Err(e) => Err(HandErr::NotSaved(format!("could not write the member record: {}", zygo_core::esc(&e.to_string())))),
        }
    }
}

/// The multiplexer of the state `ws` (AU62).
fn mux_of(ws: &Workspace) -> Mux {
    mux::open(tmux_program(), ws.tmux_socket.clone())
}

/// The `snapshot.pending` check after a member write (W§7.3). The outcome and the error are ignored: the snapshot
/// writes its own `errors.log` line.
fn after_write(paths: &Paths, ws: &Workspace, ws_id: &str) {
    let _ = snapshot::after_write(paths, &mux_of(ws), ws_id, snapshot::HOOK_WAIT);
}

/// The snapshot at agent start or at agent exit (W§7.4, PW6 option A); outcome and error ignored as in
/// [`after_write`].
fn agent_snapshot(paths: &Paths, ws: &Workspace, ws_id: &str) {
    let _ = snapshot::run(paths, &mux_of(ws), ws_id, None, false, snapshot::HOOK_WAIT);
}

/// The test gate (D9, feature `test-hooks` only): with `ZYGO_TEST_MEMBER_GATE=<dir>` and `<dir>/<point>.hold`, the
/// wrapper writes `<dir>/<point>` and waits, polling every 10 ms, until the test removes `<point>.hold`. Points:
/// `update` (`ws run`, after its first read and before the update check), `program` (`ws run`, before the OpenCode
/// program folder), `launch`, `callback`, `returned`.
#[cfg(feature = "test-hooks")]
pub(crate) fn gate(point: &str) {
    let Some(dir) = std::env::var_os("ZYGO_TEST_MEMBER_GATE").map(PathBuf::from) else { return };
    let hold = dir.join(format!("{point}.hold"));
    if !hold.exists() {
        return;
    }
    let _ = std::fs::write(dir.join(point), "");
    while hold.exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// D9: a build without `test-hooks` has no gate.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn gate(_point: &str) {}

/// AU16: the folder `<workspace cache>/<ws_id>/results/<pane>` and the absolute link `results` of the session folder
/// to it. `admin::pane_cache_create` makes or opens each part with mode 0700 and follows no link (the rule of
/// `ws forget-pane`); a refusal makes nothing.
#[cfg(unix)]
fn results_link(paths: &Paths, ws_id: &str, pane: &str, sd: &SessionDir) -> std::io::Result<()> {
    let dir = admin::pane_cache_create(paths, ws_id, "results", pane).map_err(std::io::Error::other)?;
    std::os::unix::fs::symlink(&dir, sd.results())
}

/// D11: the results link is unix only.
#[cfg(not(unix))]
fn results_link(_paths: &Paths, _ws_id: &str, _pane: &str, _sd: &SessionDir) -> std::io::Result<()> {
    Err(std::io::Error::other("needs unix"))
}

/// The 16 bytes `b` as a UUID version 4 (RFC 9562): the version 4 in byte 6, the variant `0b10` in byte 8; lowercase
/// hex in groups 8-4-4-4-12.
pub(crate) fn uuid_v4_from(mut b: [u8; 16]) -> String {
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// A fresh random session id for the pre-assign of a Claude Code member (W§8.3).
pub(crate) fn new_session_uuid() -> String {
    uuid_v4_from(rand::random())
}

/// How a member launch ended (AU17, AU60, AU73, W§8.2 step 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// A signal ended the agent or reached the launcher, or a resume failed fast.
    Resumable {
        failed_fast: bool,
    },
    Ended,
    /// The agent was not spawned.
    NotStarted,
}

/// AU17, AU73, W§8.2 step 7: no spawn is `NotStarted`; a signal received by the launcher or one that ended the agent
/// is `Resumable`; a resume that exits non-zero within [`FAST_FAIL`] of its spawn failed fast; else `Ended`.
pub(crate) fn classify(o: &LaunchOutcome, resumed: bool) -> Exit {
    if !o.spawned {
        return Exit::NotStarted;
    }
    if o.received || o.signal.is_some() {
        return Exit::Resumable { failed_fast: false };
    }
    if resumed && o.code != 0 && o.ran.is_some_and(|r| r < FAST_FAIL) {
        return Exit::Resumable { failed_fast: true };
    }
    Exit::Ended
}

/// What the session callback records for one start (AU92).
pub(crate) struct Start {
    pub zygo_session: String,
    pub agent_session: Option<String>,
    pub started_at: u64,
    pub config_dir: Option<PathBuf>,
    pub program: PathBuf,
    /// A start whose agent gets the client's bare-mode variable with a value that turns bare mode on by the client's
    /// rule (`ClientSpec::bare_env`), so no member hook runs (FIX-24, AU26).
    pub bare_env: bool,
}

/// The start write (AU92): the AU30-filtered launch with events_off computed from the arguments of this start (W§7.2),
/// `dropped_flags` (D4: the stored list stays when the filtered launch equals the stored one, else the filter's list
/// replaces it), `pending`, `config_dir` and `program`. Nothing else changes.
pub(crate) fn record_start(rec: &mut MemberRecord, launch: &zygo_workspace::state::Launch, s: &Start) {
    let f = args::filter(launch.kind, &launch.args);
    let mut kept = launch.clone();
    kept.args = f.kept;
    // FIX-24 D1: from the arguments of this start, before the filter, and its environment (round 2, finding 4);
    // always computed, so no stale value stays.
    kept.events_off = args::events_off(launch.kind, &launch.args) || s.bare_env;
    // FIX-24 diff review round 2, finding 2: the D4 compare ignores events_off, which describes the start, not the
    // saved launch.
    let same = zygo_workspace::state::Launch { events_off: rec.launch.events_off, ..kept.clone() } == rec.launch;
    if !same {
        rec.dropped_flags = f.dropped_flags;
    }
    rec.launch = kept;
    record_start_fields(rec, s);
}

/// The start fields of [`record_start`] without the launch: `pending`, `config_dir` and `program`. An accepted hand
/// resume writes only these, so the record keeps its saved launch (review round 2, finding 6(b)).
pub(crate) fn record_start_fields(rec: &mut MemberRecord, s: &Start) {
    rec.agent_session = None;
    rec.pending = Some(Pending {
        zygo_session: s.zygo_session.clone(),
        agent_session: s.agent_session.clone(),
        started_at: s.started_at,
        ..Default::default()
    });
    rec.config_dir = s.config_dir.clone();
    rec.program = Some(s.program.clone());
}

/// The undo of a hand start whose agent never started (review round 2, finding 5; round 3, finding 12). When the
/// record of `key` is exactly `written`, the record that the callback wrote, it becomes `previous` again, or the key
/// loses its record when there was none. When another write changed it since, only the `pending` of this start (the
/// zygo session of `written`) goes and the rest stays. Any other record is not changed. Gives whether it changed `ws`.
pub(crate) fn undo_start(ws: &mut Workspace, key: &str, written: &MemberRecord, previous: Option<MemberRecord>) -> bool {
    let Some(session) = written.pending.as_ref().map(|p| p.zygo_session.clone()) else { return false };
    if ws.members.get(key) == Some(written) {
        match previous {
            Some(r) => {
                ws.members.insert(key.to_string(), r);
            }
            None => {
                ws.members.remove(key);
            }
        }
        return true;
    }
    match ws.members.get_mut(key) {
        Some(r) if r.pending.as_ref().is_some_and(|p| p.zygo_session == session) => {
            r.pending = None;
            true
        }
        _ => false,
    }
}

/// The exit write (D5, AU60, AU92, H1 seam b-d). It changes a record only when its `pending` or its `zygo_session`
/// names `zygo_session`; it gives `false` with the record unchanged otherwise. `NotStarted` removes that `pending`.
/// Other exits commit that `pending` when no hook did (setting `first_started_at` from its `started_at` when absent or 0
/// and that time is not 0, T§3.2; its `agent_session` only when set and not the user's own session argument, which only
/// a hook commits; never a stored id replaced with none) and set the state; `closed_units`, `interrupted`, `clean_stop`,
/// `saved_for` and `note_pending` stay.
pub(crate) fn record_exit(rec: &mut MemberRecord, zygo_session: &str, exit: Exit) -> bool {
    let names = |r: &MemberRecord| r.pending.as_ref().is_some_and(|p| p.zygo_session == zygo_session);
    if exit == Exit::NotStarted {
        if names(rec) {
            rec.pending = None;
            return true;
        }
        return false;
    }
    if names(rec)
        && let Some(p) = rec.pending.take()
    {
        if rec.first_started_at.unwrap_or(0) == 0 && p.started_at != 0 {
            rec.first_started_at = Some(p.started_at);
        }
        rec.zygo_session = Some(p.zygo_session);
        // Review round 3, finding 6: a typed id that the agent never confirmed is not saved.
        if p.agent_session.is_some() && !p.own_session {
            rec.agent_session = p.agent_session;
        }
    }
    if rec.zygo_session.as_deref() != Some(zygo_session) {
        return false;
    }
    rec.state = match exit {
        Exit::Resumable { .. } => MemberState::Resumable,
        _ => MemberState::Ended,
    };
    true
}

/// The effective config dir of a launch environment of `kind` (AU61): the non-empty value of the client's config-folder
/// variable (`ClientSpec::config_dir_env`), joined to `cwd` when it is relative; else, and for a client with no such
/// variable, none.
pub(crate) fn effective_config_dir(kind: Agent, env: &Env, cwd: &Path) -> Option<PathBuf> {
    let v = env.get(kind.spec().config_dir_env?).filter(|v| !v.is_empty())?;
    let p = PathBuf::from(v);
    Some(if p.is_absolute() { p } else { cwd.join(p) })
}

/// The `zygo` subcommand of an agent: `claude` or `opencode` (D7).
pub(crate) fn verb(kind: Agent) -> &'static str {
    kind.spec().verb
}

/// W§8.2 step 7: the line of a launch of `kind` that ended before the agent started, with exit `code` (no newline).
pub(crate) fn not_started_line(kind: Agent, code: i32) -> String {
    format!("zygo: the {} launch failed before the agent started (exit {code})", verb(kind))
}

/// The raw bytes of `s` as one shell word for a printed command (M2 review round 3 finding 3; C6). Bytes that are
/// UTF-8 with no character that `zygo_core::esc` changes (control characters, bidi controls) give single quotes, a
/// `'` written as `'\''`. Otherwise the word is `$'…'`: each such character and each byte that is not UTF-8 as
/// `\xHH` per byte, `\` as `\\`, `'` as `\'`, the rest as it is. So the line stays one line, a terminal shows no
/// control text, and the word names the true bytes.
pub(crate) fn shell_word(s: &OsStr) -> String {
    let b = s.as_encoded_bytes();
    let escaped = |c: char| {
        let t = c.to_string();
        zygo_core::esc(&t) != t
    };
    if let Ok(t) = std::str::from_utf8(b)
        && !t.chars().any(escaped)
    {
        return format!("'{}'", t.replace('\'', r"'\''"));
    }
    let mut o = String::from("$'");
    for chunk in b.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => o.push_str(r"\\"),
                '\'' => o.push_str(r"\'"),
                c if escaped(c) => {
                    for x in c.to_string().bytes() {
                        o.push_str(&format!("\\x{x:02x}"));
                    }
                }
                c => o.push(c),
            }
        }
        for x in chunk.invalid() {
            o.push_str(&format!("\\x{x:02x}"));
        }
    }
    o.push('\'');
    o
}

/// A path as one shell word ([`shell_word`]).
pub(crate) fn quoted(p: &Path) -> String {
    shell_word(p.as_os_str())
}

/// The command that resumes the agent session `id` of the member `rec` (D7, AU3, AU61, PW16): the `zygo` launch that
/// reproduces the `ws run` resume of `rec`. Its flags are the `resume_flags` of the client's shim
/// (`client::shim_for`, K§6.1.1), from the flags that `ws run` gives `launch_opts`: `--profile`,
/// `--server` (the saved value), `--compact` (the effective compaction of AU32; none when cleared), `--yolo`, each
/// that the shim has. After `--` come the agent arguments of [`resume_argv`]: the saved `launch.args` with the resume
/// tokens of the adapter where the launcher puts them. Each value is one shell word ([`shell_word`] of the raw bytes);
/// a resume token is `<flag>=<id word>`. For a client with a config-folder variable (`ClientSpec::config_dir_env`) the
/// command starts with `<var>=<dir>` when the member has a config dir, else `env -u <var>`, as `ws run` sets the
/// variable at a resume (AU61).
pub(crate) fn resume_command(rec: &MemberRecord, id: &str, config_dir: Option<&Path>) -> String {
    let word = |v: &str| shell_word(OsStr::new(v));
    let (named, rest) = (shim_for(rec.launch.kind).resume_flags)(rec);
    let mut flags = String::new();
    for (name, value) in &named {
        match value {
            Some(v) => flags.push_str(&format!(" --{name} {}", word(v))),
            None => flags.push_str(&format!(" --{name}")),
        }
    }
    let (args, inserted) = resume_argv(adapter_for(rec.launch.kind, PathBuf::new()).as_ref(), &rest, id);
    let words: Vec<String> = args
        .iter()
        .enumerate()
        .map(|(i, a)| match a.split_once('=') {
            Some((f, v)) if inserted.contains(&i) => format!("{f}={}", word(v)),
            _ => word(a),
        })
        .collect();
    let tail = format!("{flags} -- {}", words.join(" "));
    let spec = rec.launch.kind.spec();
    let verb = spec.verb;
    match (spec.config_dir_env, config_dir) {
        (Some(var), Some(d)) => format!("{var}={} zygo {verb}{tail}", quoted(d)),
        (Some(var), None) => format!("env -u {var} zygo {verb}{tail}"),
        (None, _) => format!("zygo {verb}{tail}"),
    }
}

/// The lines `ws run` prints after the agent (D7). `rec` is the member record whose launch the resume command
/// reproduces; `resumed` is the id that this launch resumed; `kept` is the `agent_session` of the record that the exit
/// write gave back (none when it gave none or an error); `config_dir` is the config dir of this launch, for the resume
/// command.
pub(crate) fn exit_lines(
    rec: &MemberRecord,
    o: &LaunchOutcome,
    exit: Exit,
    resumed: Option<&str>,
    kept: Option<&str>,
    config_dir: Option<&Path>,
) -> Vec<String> {
    let k = verb(rec.launch.kind);
    let n = o.code;
    match exit {
        Exit::NotStarted => vec![not_started_line(rec.launch.kind, n)],
        Exit::Resumable { failed_fast: true } => match resumed {
            Some(id) => {
                let cmd = resume_command(rec, id, config_dir);
                let id = zygo_core::esc(id);
                vec![format!("zygo: resume of {k} session {id} failed (exit {n}); try: {cmd}")]
            }
            None => vec![],
        },
        Exit::Ended if n != 0 => match kept {
            Some(id) => {
                let cmd = resume_command(rec, id, config_dir);
                let id = zygo_core::esc(id);
                vec![format!("zygo: {k} exited {n}; agent session {id} is kept by the agent; to resume it: {cmd}")]
            }
            None => vec![],
        },
        _ => vec![],
    }
}

/// The pane line (workspace slice design WS§6.1; W§8.2 step 8), with no newline, or `None` when there is none. It is
/// the one decision "print the pane line or not"; each caller prints only what it returns. `hand` is the `hand` field
/// of the `MemberCtx` of the launch: a hand start has no step 8 and gets no line. An agent that was not spawned
/// (`Exit::NotStarted`) gets none. `name` is the workspace name, escaped here (C6); `session` is the tmux session.
pub(crate) fn pane_line(kind: Agent, hand: Option<&HandJoin>, exit: Exit, name: &str, session: &str) -> Option<String> {
    if hand.is_some() || exit == Exit::NotStarted {
        return None;
    }
    Some(format!(
        "zygo: {} ended; this pane is now a shell in workspace {} (tmux session {session}); tmux commands here go to that server",
        verb(kind),
        zygo_core::esc(name)
    ))
}

/// The zygo binary that the hooks and the plugin of a member run (M5 round 3, the rule of `ws run`): `exe` is
/// `current_exe()` then `canonicalize`, read before any update check, so a hook never names the deleted file after an
/// install; only when that read failed, the path of `current_exe()`.
pub(crate) fn zygo_binary(exe: &std::io::Result<PathBuf>) -> PathBuf {
    match exe {
        Ok(p) => p.clone(),
        Err(_) => std::env::current_exe().unwrap_or_default(),
    }
}

/// `%` and 1 to 10 ASCII digits (W§8.4): the tmux pane id of `$TMUX_PANE`; any other value is not a pane id and is
/// never looked up.
pub(crate) fn pane_id(v: &OsStr) -> Option<&str> {
    let s = v.to_str()?;
    let digits = s.strip_prefix('%')?;
    ((1..=10).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())).then_some(s)
}

/// The `display-message` format of [`workspace_session_of`]. `q:` writes a `|` of a name as `\|`, so no name can pass
/// as the separator.
pub(crate) const SESSION_FORMAT: &str = "#{q:session_name}|#{q:session_group}";

/// The session name and the group name of an answer to [`SESSION_FORMAT`]: the two parts at the one `|` that no `\`
/// escapes. `None` with no such `|` or with more than one.
fn session_and_group(display: &str) -> Option<(&str, &str)> {
    let bytes = display.as_bytes();
    let (mut i, mut sep) = (0, None);
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'|' if sep.replace(i).is_some() => return None,
            _ => {}
        }
        i += 1;
    }
    sep.map(|at| (&display[..at], &display[at + 1..]))
}

/// The base session `zygo-<name>` (valid name) of an answer to [`SESSION_FORMAT`]: the group when the session is in
/// one (a grouped view, or the base itself), else the session.
pub(crate) fn base_session(display: &str) -> Option<&str> {
    let (session, group) = session_and_group(display)?;
    let base = if group.is_empty() { session } else { group };
    base.strip_prefix("zygo-").is_some_and(valid_name).then_some(base)
}

/// The workspace pane check of W§8.4 on the answer of `display -p` [`SESSION_FORMAT`]: the base session is
/// `zygo-<name>`, and its `@zygo-ws`, which `show_option` reads for that session only (never for a view), is a valid
/// id (AU84) equal to `ws_id`. Gives the base session.
pub fn workspace_session_of(display: &str, ws_id: &OsStr, show_option: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let base = base_session(display)?;
    let id = show_option(base)?;
    (valid_ws_id(&id) && OsStr::new(&id) == ws_id).then(|| base.to_string())
}

/// The launch's own session argument (AU94): the value of Claude Code `--resume`/`-r` or `--session-id`, or OpenCode
/// `--session`/`-s`, by AU30's walk (a flag value or a token after `--` is not a flag); only a flag with exactly one
/// value names a session, so `--resume` with no id (the picker) gives none.
pub(crate) fn own_session(kind: Agent, args: &[String]) -> Option<String> {
    let names = kind.spec().session_id_flags;
    args::occurrences(kind, args).into_iter().find(|o| names.contains(&o.name) && o.values.len() == 1).and_then(|o| o.values.into_iter().next())
}

/// The zygo session of a live launcher of `rec` (S9, the rule of `Store::live_launcher`): the first of its
/// `zygo_session` and its `pending.zygo_session` that is a valid session id and names a live session folder.
pub(crate) fn live_session(sessions_dir: &Path, rec: &MemberRecord) -> Option<String> {
    let committed = rec.zygo_session.as_deref();
    let pending = rec.pending.as_ref().map(|p| p.zygo_session.as_str());
    committed.into_iter().chain(pending).find(|id| valid_session_id(id) && zygo_core::session_dir::live(&sessions_dir.join(id))).map(String::from)
}

/// Why a hand start may not use a pane key (AU94, W-C9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Conflict {
    /// The record is `running` or `resumable` with this agent session; `command` resumes it (AU61).
    Resumable { id: String, command: String },
    /// The record has a live launcher; `id` is its agent session, else the zygo session of that launcher.
    Live { id: String },
    /// The agent session `id` belongs to the record of the pane key `other`.
    OtherKey { id: String, other: String },
}

impl Conflict {
    /// The reason in `zygo: this agent is not saved by the workspace: <reason>` (W§8.4); ids escaped (C6).
    pub(crate) fn reason(&self, key: &str) -> String {
        match self {
            Conflict::Resumable { id, .. } => format!("pane {key} holds resumable session {}", zygo_core::esc(id)),
            Conflict::Live { id } => format!("pane {key} holds session {}, whose launcher is still running", zygo_core::esc(id)),
            Conflict::OtherKey { id, other } => format!("agent session {} belongs to pane {other}", zygo_core::esc(id)),
        }
    }

    /// The refusal line of a hand start (AU94, W-C9), without the line end.
    pub(crate) fn line(&self, key: &str) -> String {
        let reason = self.reason(key);
        match self {
            Conflict::Resumable { command, .. } => {
                format!("zygo: {reason}; to resume it: {command}; or run zygo ws forget-pane {key}")
            }
            Conflict::Live { .. } => format!("zygo: {reason}; zygo starts no second agent on it"),
            Conflict::OtherKey { other, .. } => {
                format!("zygo: {reason}; resume it in that pane, or run zygo ws forget-pane {other}")
            }
        }
    }
}

/// The AU94 and W-C9 checks of a hand start of agent kind `kind` on the pane key `key` (D3): first a record under
/// another key, not `ended`, of any agent kind, whose `agent_session` is the launch's own session argument `own`, or
/// whose `pending.agent_session` is `own` while the launcher of that pending start is live (`live` of the record
/// without its committed `zygo_session`); then a live launcher on `key` (`live` gives its zygo session); then a `running` or
/// `resumable` record of `key` with an `agent_session`, unless that id is `own` and the record's kind is `kind`. Any
/// other record, or none, gives none.
pub(crate) fn conflict(
    ws: &Workspace,
    key: &str,
    kind: Agent,
    own: Option<&str>,
    live: &dyn Fn(&MemberRecord) -> Option<String>,
) -> Option<Conflict> {
    // W-C9 (review round 2, finding 1): the committed id, and the id of a start that is not committed yet while the
    // launcher of that start is live (review round 3, finding 5: a start whose launcher died holds nothing).
    let pending_live = |r: &MemberRecord| {
        let mut start = r.clone();
        start.zygo_session = None;
        live(&start).is_some()
    };
    let holds = |r: &MemberRecord, id: &str| {
        r.agent_session.as_deref() == Some(id) || (r.pending.as_ref().and_then(|p| p.agent_session.as_deref()) == Some(id) && pending_live(r))
    };
    // A member with no pane (automatic enlistment) holds no id here: the workspace does not save or resume it, and its
    // record can stay after a killed launcher until the next enlistment.
    if let Some(own) = own
        && let Some((other, _)) = ws.members.iter().find(|(k, r)| k.as_str() != key && !r.direct && r.state != MemberState::Ended && holds(r, own))
    {
        return Some(Conflict::OtherKey { id: own.to_string(), other: other.clone() });
    }
    let rec = ws.members.get(key)?;
    if let Some(z) = live(rec) {
        return Some(Conflict::Live { id: rec.agent_session.clone().unwrap_or(z) });
    }
    // AU94: only a start of the record's own agent kind with its id is the printed resume (review round 2, finding 2).
    let own_resume = |a: &str| own == Some(a) && rec.launch.kind == kind;
    match &rec.agent_session {
        Some(a) if matches!(rec.state, MemberState::Running | MemberState::Resumable) && !own_resume(a) => {
            Some(Conflict::Resumable { id: a.clone(), command: resume_command(rec, a, rec.config_dir.as_deref()) })
        }
        _ => None,
    }
}

/// The key of another member that holds the member name `name` (M§6): the first record of `ws.members` with a key
/// other than `key` whose stored name passes the grammar (AU84) and equals `name`. The record owns the name, as mail
/// resolves it and `forget-pane` removes it; a `ws.panes` entry holds none (ML-7 review round 1, F2).
pub(crate) fn name_holder(ws: &Workspace, key: &str, name: &str) -> Option<String> {
    ws.members.iter().find(|(k, r)| k.as_str() != key && r.valid_name() == Some(name)).map(|(k, _)| k.clone())
}

/// The record of `key` that [`join`] keeps: the accepted resume only, whose `agent_session` is `own` and whose kind is
/// `kind` (review round 2, finding 6(b)).
pub(crate) fn kept<'a>(ws: &'a Workspace, key: &str, kind: Agent, own: Option<&str>) -> Option<&'a MemberRecord> {
    let own = own?;
    ws.members.get(key).filter(|r| r.agent_session.as_deref() == Some(own) && r.launch.kind == kind)
}

/// R§7.4 bullet 2: the pin of the first start that applied a repository profile from a default-branch read; a saved
/// pin is never replaced.
pub(crate) fn first_pin(rec: &mut MemberRecord, pin: Option<&Pin>) {
    if rec.launch.definition.is_none() {
        rec.launch.definition = pin.cloned();
    }
}

/// R§7.4 bullet 2: the pin of the record that a hand start keeps for its own resume ([`kept`]), else none.
pub(crate) fn kept_pin(ws: &Workspace, key: &str, kind: Agent, own: Option<&str>) -> Option<Pin> {
    kept(ws, key, kind, own).and_then(|r| r.launch.definition.clone())
}

/// The locked write of a hand start (M3 D2, M§6), in the closure of [`Callback::hand_write`]: a marker name
/// (`h.marker`, chosen before the lock) that another key holds is `HandErr::Stop` with its line; then [`join`], whose
/// refusal is `HandErr::NotSaved`; then the record's name is the marker name, so the record and the view agree
/// (AU58; ML-7 review round 1, F4), except that with no `--name` a kept record renamed under the lock keeps its name
/// (ML-8 review round 1, F1). An `Err` leaves `ws` unchanged.
pub(crate) fn hand_join(
    ws: &mut Workspace,
    key: &str,
    launch: &zygo_workspace::state::Launch,
    start: &Start,
    h: &HandJoin,
    live: &dyn Fn(&MemberRecord) -> Option<String>,
) -> Result<(), HandErr> {
    let taken = h.marker.as_deref().and_then(|n| name_holder(ws, key, n).map(|holder| name_taken_line(n, &holder)));
    if let Some(line) = &taken
        && !h.derived
    {
        return Err(HandErr::Stop(line.clone()));
    }
    // ML-8 review round 1, F1: with no `--name`, a kept record whose name under the lock is not the marker name was
    // renamed by `ws name` after the marker was read; the rename wins.
    let renamed = h.name.is_none()
        && kept(ws, key, launch.kind, h.own_session.as_deref())
            .is_some_and(|r| r.valid_name() != h.marker.as_deref() && !(h.derived && r.valid_name().is_none()));
    join(ws, key, launch, start, h.own_session.as_deref(), live).map_err(HandErr::NotSaved)?;
    if !renamed && let Some(rec) = ws.members.get_mut(key) {
        rec.name = h.marker.clone().filter(|_| taken.is_none());
        rec.name_derived |= h.derived && rec.name.is_some();
    }
    Ok(())
}

/// The one start write of a hand start (D2, W§8.4), in the closure of the callback's locked write: the phase must be
/// `up` or `draining`; then [`conflict`]; then the record of `key` is kept for the accepted resume (`own` is its
/// `agent_session` and its kind is the launch's kind) and replaced by a new one otherwise; then state `running`, and
/// [`record_start_fields`] for a kept record (its saved launch stays, except launch.events_off, which the typed
/// arguments of this start give, W§7.2) or [`record_start`] for a new one; then `own`
/// becomes `pending.agent_session` when the start has no pre-assign (W-C9). An `Err` holds the reason, with `ws`
/// unchanged.
pub(crate) fn join(
    ws: &mut Workspace,
    key: &str,
    launch: &zygo_workspace::state::Launch,
    start: &Start,
    own: Option<&str>,
    live: &dyn Fn(&MemberRecord) -> Option<String>,
) -> Result<(), String> {
    if !matches!(ws.phase, Phase::Up | Phase::Draining) {
        return Err(format!("a member starts only in phase up or draining, not {}", format!("{:?}", ws.phase).to_lowercase()));
    }
    if let Some(c) = conflict(ws, key, launch.kind, own, live) {
        return Err(c.reason(key));
    }
    let keep = kept(ws, key, launch.kind, own).is_some();
    if !keep {
        ws.members.remove(key);
    }
    let rec = ws.members.entry(key.to_string()).or_insert_with(|| MemberRecord::new(launch.kind));
    rec.state = MemberState::Running;
    if keep {
        // The accepted resume keeps the saved launch (review round 2, finding 6(b)).
        record_start_fields(rec, start);
        // FIX-24 D1: the saved launch stays; events_off describes the arguments typed for this start and its
        // environment (round 2, finding 4).
        rec.launch.events_off = args::events_off(launch.kind, &launch.args) || start.bare_env;
    } else {
        record_start(rec, launch, start);
    }
    // W-C9: the own session argument is the agent session of this start until a hook commits or replaces it (review
    // round 2, finding 1).
    if let (Some(p), Some(o)) = (rec.pending.as_mut(), own)
        && p.agent_session.is_none()
    {
        p.agent_session = Some(o.to_string());
        // Review round 3, finding 6: only a member hook commits it.
        p.own_session = true;
    }
    Ok(())
}

/// The outcome of the W§8.4 checks of a hand start.
pub(crate) enum HandStart {
    /// Not a member: a v1 launch.
    V1,
    /// Not a member after a printed line (the not-saved line or the AU98 line): a v1 launch, or with `--name` exit 1
    /// with that one line (ML-7 review round 1, F3).
    V1Said,
    /// A member with its pane key.
    Member(Box<MemberCtx>),
    /// AU94 or W-C9 refuses: print the line, exit 1, start nothing.
    Refused(String),
}

/// Gives the window of the hand-started member `key` its name, when the pane is alone in the window and the window has
/// its automatic name or the earlier `@zygo-name` of the pane. A name that the user chose stays. Best effort: a tmux
/// failure is ignored.
fn name_window(ws: &Workspace, key: &str, name: &str) {
    let mux = mux_of(ws);
    let Ok(lines) = mux.list_panes(&ws.tmux_session) else { return };
    let rows: Vec<_> = lines.iter().filter_map(|l| mux::parse_pane_line(l).ok()).collect();
    let Some((window, pane)) = rows.iter().find(|(_, p)| p.key == key) else { return };
    if rows.iter().filter(|(w, _)| w.index == window.index).count() != 1 {
        return;
    }
    let earlier = mux.show_pane_option(&pane.id, NAME_OPTION).ok().flatten();
    if (window.automatic_rename || earlier.as_deref() == Some(window.name.as_str()))
        && mux.rename_window(&ws.tmux_session, window.index, name).is_ok()
    {
        let _ = mux.set_pane_option(&pane.id, NAME_OPTION, name);
    }
}

/// The not-saved line of W§8.4 with `reason`.
fn not_saved(reason: &str) {
    print_err(&format!("{NOT_SAVED}{reason}\n"));
}

/// The W§8.4 checks of a hand start, in the order of the spec. `env` reads the process environment; `tmux` gives the
/// tmux program and is called only after the `ZYGO_SESSION`, `TMUX`, `TMUX_PANE` and `ZYGO_WORKSPACE` checks (D8). A
/// failure before the pane is known as a workspace pane is a silent v1 launch, except a state whose `tmux_socket`
/// fails AU54 or is not the socket of `$TMUX`, and a socket of `$TMUX` that fails AU54 or AU62; later failures print
/// the not-saved line (paths and ids escaped, C6) and give `HandStart::V1Said`. Nothing is written before the pane key (W§7.4 step 4, AU79); the record is written by the callback.
pub(crate) fn hand_start(
    mut launch: zygo_workspace::state::Launch,
    name: Option<String>,
    env: &dyn Fn(&str) -> Option<OsString>,
    paths: &Paths,
    tmux: &dyn Fn() -> PathBuf,
) -> HandStart {
    if !cfg!(unix) || env("ZYGO_SESSION").is_some() {
        return HandStart::V1;
    }
    let Some(tmux_env) = env("TMUX").filter(|v| !v.is_empty()) else { return HandStart::V1 };
    let Some(pane_var) = env("TMUX_PANE") else { return HandStart::V1 };
    let Some(pane) = pane_id(&pane_var) else { return HandStart::V1 };
    let Some(ws_var) = env("ZYGO_WORKSPACE") else { return HandStart::V1 };
    let Some(id) = ws_var.to_str().filter(|v| valid_ws_id(v)) else { return HandStart::V1 };
    let tmux = tmux();
    let Some(sock) = up::server(&tmux, None, Some(&tmux_env)).socket().map(Path::to_path_buf) else {
        return HandStart::V1;
    };
    let store = Store::open(paths, id);
    let read = store.read();
    // FIX-30 (AU54): the saved socket before any use; the compare below prints it.
    if let Ok(Some(ws)) = &read
        && let Err(e) = repair::check_saved_socket(ws)
    {
        not_saved(e.to_string().trim_start_matches("zygo: "));
        return HandStart::V1Said;
    }
    if let Ok(Some(ws)) = &read
        && ws.tmux_socket.as_deref() != Some(sock.as_path())
    {
        let a = ws.tmux_socket.as_deref().map_or_else(|| "none".to_string(), |p| p.display().to_string());
        not_saved(&format!("the workspace state names tmux server {}, not {}", zygo_core::esc(&a), zygo_core::esc(&sock.display().to_string())));
        return HandStart::V1Said;
    }
    // FIX-30 (AU54): the socket of `$TMUX` before its first use (AU62, then `display` at the next lines). A saved
    // socket reaches here only when it equals `sock` and passed the check above; this one matters for a state that is
    // missing or cannot be read.
    if check_path(&sock).is_err() {
        not_saved(UNSAFE_PATH_MESSAGE.trim_start_matches("zygo: "));
        return HandStart::V1Said;
    }
    if let Err(t) = up::socket_is_private(&sock, false) {
        not_saved(&zygo_core::esc(&t));
        return HandStart::V1Said;
    }
    let mux = mux::open(tmux, Some(sock));
    let Ok(answer) = mux.display(pane, SESSION_FORMAT) else { return HandStart::V1 };
    let grouped = session_and_group(&answer).is_some_and(|(_, group)| !group.is_empty());
    let owner = |base: &str| {
        // A group can outlive its base, and a base of the same name made later is not in it.
        if grouped && mux.display(&format!("={base}:"), "#{session_group}").ok().as_deref() != Some(base) {
            return None;
        }
        mux.show_session_option(base, "@zygo-ws").ok().flatten()
    };
    let Some(session) = workspace_session_of(&answer, &ws_var, &owner) else { return HandStart::V1 };
    if launch.server.as_deref().is_some_and(args::has_user_info) {
        print_err(&format!("{AU98_LINE}\n"));
        return HandStart::V1Said;
    }
    let ws = match read {
        Ok(Some(ws)) => ws,
        Ok(None) => {
            not_saved(&format!("no workspace state for {id}"));
            return HandStart::V1Said;
        }
        Err(e) => {
            not_saved(&zygo_core::esc(&e.to_string()));
            return HandStart::V1Said;
        }
    };
    if ws.tmux_session != session {
        not_saved(&format!("the workspace state names tmux session {}, not {}", zygo_core::esc(&ws.tmux_session), zygo_core::esc(&session)));
        return HandStart::V1Said;
    }
    if let Err(line) = super::client::resolve_selection(&ws, launch.kind, &mut launch.args) {
        return HandStart::Refused(line);
    }
    let key = match snapshot::assign_key(&store, &mux, pane) {
        Ok(k) => k,
        Err(e) => {
            not_saved(&zygo_core::esc(&e.to_string()));
            return HandStart::V1Said;
        }
    };
    let own = own_session(launch.kind, &launch.args);
    if let Some(c) = conflict(&ws, &key, launch.kind, own.as_deref(), &|r| live_session(&paths.sessions_dir, r)) {
        return HandStart::Refused(c.line(&key));
    }
    // M§6: a name that another key holds refuses after the W§8.4 checks and `conflict`.
    if let Some(n) = name.as_deref()
        && let Some(holder) = name_holder(&ws, &key, n)
    {
        return HandStart::Refused(name_taken_line(n, &holder));
    }
    // M§9a: the marker name is `--name`, else the name of the record that `join` keeps.
    let resume = enlist::resume_of(launch.kind, &launch.args);
    let keeps = kept(&ws, &key, launch.kind, resume.as_deref());
    // A record of an earlier session on this pane that this start does not resume: the start is a new identity (D15).
    // A record that no start wrote (of `zygo up` or [`snapshot::new_identity_key`]) is the pane's own.
    let earlier = ws.members.get(&key).filter(|r| {
        keeps.is_none() && (r.pending.is_some() || r.zygo_session.is_some() || r.agent_session.is_some() || r.first_started_at.is_some())
    });
    let mut marker = name.clone().or_else(|| keeps.and_then(|r| r.valid_name().map(String::from)));
    let (mut derived, mut back) = (false, None);
    // Else the earlier name of a resumed session.
    if marker.is_none()
        && let Some(own) = &resume
        && let Some(r) = enlist::resumed(&ws, launch.kind, own)
    {
        if r.held {
            print_err(&format!("{}\n", enlist::name_gone_line(&r.name)));
        } else {
            (marker, derived, back) = (Some(r.name), r.name_derived, Some((own.clone(), r.name_derived)));
        }
    }
    // Else the pane's own name, which the user chose.
    if marker.is_none() {
        let pane_name = ws.members.get(&key).filter(|r| !r.name_derived).and_then(|r| r.valid_name());
        marker = pane_name.filter(|n| name_holder(&ws, &key, n).is_none()).map(String::from);
    }
    // Else the name that the launcher of a wrapped window chose, unless a record or a listed session has it (it was
    // chosen for an earlier session of this pane); else a new derived name (D14, D15). None when each name is held.
    if marker.is_none() {
        let chosen = mux.show_pane_option(pane, NAME_OPTION).ok().flatten().filter(|n| valid_member_name(n));
        let used = |n: &str| ws.members.values().any(|r| r.valid_name() == Some(n)) || ws.identities.iter().any(|i| i.name == n);
        marker = chosen.filter(|n| !used(n));
        if marker.is_none() {
            let _ = store.update_existing(WRAPPER_WAIT, &mut |ws| {
                marker = enlist::next_name(ws, &enlist::name_candidates(&ws.name, id));
                Ok(())
            });
        }
        derived = marker.is_some();
    }
    let key = match earlier.map(|_| snapshot::new_identity_key(&store, &mux, pane, &key, launch.kind, marker.as_deref())) {
        None => key,
        Some(Ok(k)) => k,
        Some(Err(e)) => {
            not_saved(&zygo_core::esc(&e.to_string()));
            return HandStart::V1Said;
        }
    };
    // R§7.4: a hand resume of a kept record uses its pin.
    launch.definition = kept_pin(&ws, &key, launch.kind, own.as_deref());
    HandStart::Member(Box::new(MemberCtx {
        ws_id: id.to_string(),
        pane: key,
        store,
        launch,
        hand: Some(HandJoin { own_session: own, name, marker: marker.clone(), derived, resume: back }),
        name: marker,
    }))
}

/// What the direct start (E§5.1 step 3) gives a launch that is not a pane member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Direct {
    /// No git repository (E AU15): a plain launch, with no line.
    Plain,
    /// A plain launch after this line (E§8).
    PlainSaid(String),
    /// A direct member of the workspace of this checkout.
    Enlist(zygo_workspace::enlist::Found),
    /// Print this line, exit 1, start nothing (`--name`, E§8).
    Stop(String),
}

/// E§8: the outcome of a failed checkout lookup. Code 2 (no git repository): a plain launch with no line, or with
/// `--name` the line `NAME_NEEDS_REPO`. Each other failure (git not found, a git call that fails or passes its bound):
/// `zygo: this session is not in the workspace: <reason>` (escaped, C6) and a plain launch, or with `--name` the same
/// line with `; nothing started`.
pub(crate) fn direct_failure(e: &up::Exit, named: bool) -> Direct {
    if e.code == 2 {
        return if named { Direct::Stop(zygo_workspace::enlist::NAME_NEEDS_REPO.to_string()) } else { Direct::Plain };
    }
    let line = format!("zygo: this session is not in the workspace: {}", zygo_core::esc(&e.message));
    if named {
        Direct::Stop(format!("{line}; nothing started"))
    } else {
        Direct::PlainSaid(line)
    }
}

/// The direct start (E§5.1 step 3, E§5.2): one `find_checkout` at `cwd` with the 5 s bound (E AU2), `git` as the
/// program of `git worktree list` (the seam of `find_checkout_with`). A checkout gives `Enlist` with `state_seen` when a
/// state of its workspace exists or cannot be read; a failure gives [`direct_failure`].
pub(crate) fn direct_start(cwd: &Path, git: &OsStr, paths: &Paths, named: bool) -> Direct {
    match up::find_checkout_with(cwd, up::GIT_BOUND, git, &paths.workspace_cache_dir()) {
        Ok((co, _, main_root)) => {
            let id = zygo_workspace::identity::workspace_id(&co.common_dir);
            let state_seen = !matches!(Store::open(paths, &id).read(), Ok(None));
            Direct::Enlist(zygo_workspace::enlist::Found { top: co.top, common_dir: co.common_dir, main_root, state_seen })
        }
        Err(e) => direct_failure(&e, named),
    }
}

/// The restore record of a direct launch (restore design §4.1, D5, D10): every direct launch writes one, and a Claude
/// Code launch with no session argument pre-assigns its id, as [`run_classified`] does for a pane. A user session
/// argument stays as typed: its id is the one the record holds, as `Resume`, which [`launch_direct`] runs without the
/// resume arguments. A client with no pre-assign, or an argument with no id (the picker), gives a record with no id.
fn direct_session(adapter: &dyn AgentAdapter, opts: &mut LaunchOpts) {
    opts.restore = true;
    if opts.agent_session.is_some() || adapter.agent().spec().resume != ResumeKind::Preassign {
        return;
    }
    opts.agent_session = if adapter.has_session_arg(&opts.args) {
        own_session(adapter.agent(), &opts.args).map(AgentSession::Resume)
    } else {
        Some(AgentSession::Preassign(new_session_uuid()))
    };
}

/// The direct v1 launch ([`direct_session`]).
fn launch_direct(adapter: &dyn AgentAdapter, mut opts: LaunchOpts) -> LaunchOutcome {
    direct_session(adapter, &mut opts);
    match opts.agent_session {
        Some(AgentSession::Resume(_)) => launch(&KeepArgs(adapter), opts),
        _ => launch(adapter, opts),
    }
}

/// An adapter that adds no resume argument: the user's own session argument is already in the arguments, and the
/// `Resume` session of [`direct_session`] only gives the id to the restore record.
struct KeepArgs<'a>(&'a dyn AgentAdapter);

impl AgentAdapter for KeepArgs<'_> {
    fn agent(&self) -> Agent {
        self.0.agent()
    }
    fn program(&self) -> &str {
        self.0.program()
    }
    fn install_hint(&self) -> &str {
        self.0.install_hint()
    }
    fn picked_model(&self, args: &[String]) -> Option<String> {
        self.0.picked_model(args)
    }
    fn picked_role(&self, args: &[String], cfg: &SessionConfig) -> Option<String> {
        self.0.picked_role(args, cfg)
    }
    fn picked_pin(&self, args: &[String]) -> Option<String> {
        self.0.picked_pin(args)
    }
    fn build(&self, ctx: &LaunchCtx) -> anyhow::Result<ChildSpec> {
        self.0.build(ctx)
    }
    fn preflight(&self, ctx: &LaunchCtx) -> Result<(), Preflight> {
        self.0.preflight(ctx)
    }
    fn after_preflight(&self, ctx: &LaunchCtx) -> Vec<String> {
        self.0.after_preflight(ctx)
    }
    fn refusal(&self, ctx: &LaunchCtx) -> Option<String> {
        self.0.refusal(ctx)
    }
    fn has_session_arg(&self, args: &[String]) -> bool {
        self.0.has_session_arg(args)
    }
    fn preassign_args(&self, id: &str) -> Vec<String> {
        self.0.preassign_args(id)
    }
    fn resume_args(&self, _id: &str) -> Vec<String> {
        vec![]
    }
    fn deliver_plugins(&self, req: &PluginRequest<'_>) -> PluginDelivery {
        self.0.deliver_plugins(req)
    }
    fn env_rows(&self, parent: &Env, cfg: &Merged, set: &[(String, String)], transport: zygo_core::Transport) -> (Env, Vec<String>) {
        self.0.env_rows(parent, cfg, set, transport)
    }
    fn end_guard(&self, cfg: &SessionConfig, env: &Env, cache: &Path, log: Box<dyn Fn(&str, bool)>) -> Option<Box<dyn std::any::Any>> {
        self.0.end_guard(cfg, env, cache, log)
    }
    fn prepare_resume(&self, r: &mut ResumeCtx<'_>) -> Resumed {
        self.0.prepare_resume(r)
    }
}

/// True when a hand-started launch carries an explicit native resume flag (not `--session-id` for a fresh session).
fn is_hand_resume(kind: Agent, args: &[String]) -> bool {
    let names = kind.spec().session_id_flags;
    args::occurrences(kind, args).into_iter().any(|o| names.contains(&o.name) && o.name != "--session-id" && o.values.len() == 1)
}

/// The outcome of the launch of [`launch_hand`] in this process.
static LAUNCHED: Mutex<Option<LaunchOutcome>> = Mutex::new(None);

/// The outcome of the launch that a verb of this process ran; `None` when it ran none. `ws wrap` reads it, because a
/// verb gives only the exit code.
pub(crate) fn take_launch_outcome() -> Option<LaunchOutcome> {
    LAUNCHED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The exit code of `o`, which [`take_launch_outcome`] gives afterwards.
fn record_launch(o: LaunchOutcome) -> i32 {
    let code = o.code;
    *LAUNCHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(o);
    code
}

/// `zygo claude` and `zygo opencode` (W§8.4): the hand-start checks, then a v1 launch, the member wrapper, or the
/// refusal (exit 1). `adapter` makes the adapter for a zygo binary path: a member gets the path by the rule of `ws run`
/// ([`zygo_binary`], M3 A1); a v1 launch gets `current_exe()` as before. The update check of these verbs runs before
/// this and makes no check when `ZYGO_WORKSPACE` is set, so a member's binary is never replaced before the read.
pub(crate) fn launch_hand(
    adapter: &dyn Fn(PathBuf) -> Box<dyn AgentAdapter>,
    mut opts: LaunchOpts,
    launch: zygo_workspace::state::Launch,
    name: Option<String>,
) -> i32 {
    // M§6: the `--name` grammar first, before any tmux call or write.
    if let Some(n) = name.as_deref()
        && !valid_member_name(n)
    {
        print_err(&format!("{}\n", bad_name_line(n)));
        return 1;
    }
    let paths = opts.paths.clone();
    let named = name.is_some();
    let kind = launch.kind;
    match hand_start(launch, name.clone(), &|k| std::env::var_os(k), &paths, &tmux_program) {
        // M§6: `--name` asks for a named member or nothing. Where zygo has no workspaces (OP5) it has no member.
        HandStart::V1 if named && !cfg!(unix) => {
            print_err(&format!("{NAME_NEEDS_PANE}\n"));
            1
        }
        // Automatic enlistment (E AU1, E§5.1 step 3): a launch that is not a pane member, also after a not-saved line
        // and with `--name`, is a direct member of the workspace of its repository; the launcher enlists it at the
        // checkout that the direct start found (`LaunchOpts.enlist_at`). Outside a repository it is a plain launch, and
        // each other failure prints the line of E§8; with `--name` both stop the launch (E§8).
        HandStart::V1 | HandStart::V1Said => {
            if cfg!(unix) {
                match direct_start(&opts.cwd, OsStr::new("git"), &paths, named) {
                    Direct::Plain => {}
                    Direct::PlainSaid(line) => print_err(&format!("{line}\n")),
                    Direct::Stop(line) => {
                        print_err(&format!("{line}\n"));
                        return 1;
                    }
                    Direct::Enlist(found) => {
                        let id = zygo_workspace::identity::workspace_id(&found.common_dir);
                        if let Ok(Some(ws)) = Store::open(&paths, &id).read()
                            && let Err(line) = super::client::resolve_selection(&ws, kind, &mut opts.args)
                        {
                            print_err(&format!("{line}\n"));
                            return 1;
                        }
                        opts.enlist = true;
                        opts.enlist_name = name;
                        opts.enlist_at = Some(found);
                    }
                }
            }
            record_launch(launch_direct(adapter(std::env::current_exe().unwrap_or_default()).as_ref(), opts))
        }
        HandStart::Member(m) => {
            opts.args = m.launch.args.clone();
            if let Some(hand) = &m.hand
                && let Ok(Some(ws)) = m.store.read()
                && let Some(rec) = kept(&ws, &m.pane, m.launch.kind, hand.own_session.as_deref())
            {
                opts.pane_output_style = rec.launch.pane_output_style.clone();
                opts.pane_work_size = rec.launch.pane_work_size.clone().map(toml::Value::String);
                opts.pane_role_effort = rec.launch.pane_role_effort.clone();
                if is_hand_resume(m.launch.kind, &m.launch.args) {
                    opts.transport_override = rec
                        .overrides
                        .as_ref()
                        .and_then(|v| serde_json::from_value::<zygo_core::overrides::Overrides>(v.clone()).ok())
                        .and_then(|o| o.transport);
                    opts.session_output_style =
                        rec.overrides.as_ref().and_then(|v| v.get("output_style")).and_then(|v| v.as_str()).map(str::to_owned);
                    opts.session_work_size = rec.overrides.as_ref().and_then(|v| v.get("work_size")).and_then(|v| v.as_str()).map(str::to_owned);
                    opts.session_role_effort = rec
                        .overrides
                        .as_ref()
                        .and_then(|v| serde_json::from_value::<zygo_core::overrides::Overrides>(v.clone()).ok())
                        .map(|o| o.parsed_role_effort())
                        .unwrap_or_default();
                }
            }
            opts.definition = m.launch.definition.clone();
            let zygo = zygo_binary(&std::env::current_exe().and_then(std::fs::canonicalize));
            record_launch(run_wrapped(adapter(zygo).as_ref(), opts, &m))
        }
        HandStart::Refused(line) => {
            print_err(&format!("{line}\n"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use zygo_config::repo_def::Pin;
    use zygo_core::Agent;
    use zygo_launch::env::Env;
    use zygo_launch::launcher::LaunchOutcome;
    use zygo_workspace::state::{CompactOverride, Launch, MemberRecord, MemberState, Pane, Pending, Phase, Subagent};

    fn out(code: i32, signal: Option<i32>, received: bool, ran: u64) -> LaunchOutcome {
        LaunchOutcome { code, signal, spawned: true, received, ran: Some(Duration::from_secs(ran)) }
    }
    fn not_spawned(code: i32) -> LaunchOutcome {
        LaunchOutcome { code, signal: None, spawned: false, received: false, ran: None }
    }

    fn direct(agent: Agent, args: &[&str]) -> (LaunchOpts, Box<dyn AgentAdapter>) {
        let a = adapter_for(agent, PathBuf::new());
        let p = |s: &str| PathBuf::from(s);
        let paths = Paths {
            config_file: p("c"),
            cache_dir: p("k"),
            data_dir: p("d"),
            sessions_dir: p("s"),
            marketplaces_dir: p("m"),
            plugin_store: p("ps"),
            approvals_file: p("a"),
            usage_db: p("u"),
        };
        let mut o = LaunchOpts::new(Env::default(), p("w"), paths);
        o.args = args.iter().map(|s| s.to_string()).collect();
        direct_session(a.as_ref(), &mut o);
        (o, a)
    }

    #[test]
    fn workspace_session_of_needs_a_zygo_session_and_the_same_id() {
        let id = "0123456789abcdef";
        let w = |out: &str, owner: &str, env: &str| workspace_session_of(out, std::ffi::OsStr::new(env), &|_| Some(owner.to_string()));
        assert_eq!(w("zygo-app|", id, id), Some("zygo-app".into()));
        assert_eq!(w("zygo-my-app-2|", id, id), Some("zygo-my-app-2".into()));
        for (out, owner, env) in [
            ("zygo-app|", "", id),
            ("plain|", id, id),
            ("zygo-App|", id, id),
            ("zygo-|", id, id),
            ("zygo-app|", id, "fedcba9876543210"),
            ("zygo-app|", "0123456789ABCDEF", "0123456789ABCDEF"),
            ("zygo-app x|", id, id),
            ("zygo-app|", id, ""),
        ] {
            assert_eq!(w(out, owner, env), None, "{out:?} {owner:?} {env:?}");
        }
    }

    #[test]
    fn restore_preassign_claude_code_gets_a_session_id_that_the_record_holds() {
        let (o, a) = direct("claude-code".parse::<Agent>().unwrap(), &["-p", "hi"]);
        assert!(o.restore);
        let Some(AgentSession::Preassign(id)) = &o.agent_session else { panic!("{:?}", o.agent_session) };
        assert_eq!(a.preassign_args(id), [format!("--session-id={id}")]);
        assert!(!a.has_session_arg(&o.args), "the user arguments hold none");
    }

    #[test]
    fn restore_preassign_a_user_resume_keeps_the_arguments_and_the_record_holds_its_id() {
        let (o, a) = direct("claude-code".parse::<Agent>().unwrap(), &["--resume", "abc", "-p", "hi"]);
        assert!(o.restore);
        assert_eq!(o.agent_session, Some(AgentSession::Resume("abc".into())));
        assert!(KeepArgs(a.as_ref()).resume_args("abc").is_empty(), "the launcher adds no argument");
        assert_eq!(o.args, ["--resume", "abc", "-p", "hi"]);
    }

    #[test]
    fn restore_preassign_a_resume_with_no_id_gives_a_record_with_no_id() {
        let (o, _) = direct("claude-code".parse::<Agent>().unwrap(), &["--resume"]);
        assert!(o.restore);
        assert_eq!(o.agent_session, None);
    }

    #[test]
    fn restore_preassign_opencode_gets_a_record_and_no_session_id() {
        let (o, _) = direct("opencode".parse::<Agent>().unwrap(), &["run", "hi"]);
        assert!(o.restore);
        assert_eq!(o.agent_session, None);
    }

    #[test]
    fn uuid_v4_from_sets_only_the_version_and_variant_bits() {
        // RFC 9562: version 4 in byte 6, variant 0b10 in byte 8
        let b: [u8; 16] = std::array::from_fn(|i| i as u8); // 0x00..=0x0f
        assert_eq!(uuid_v4_from(b), "00010203-0405-4607-8809-0a0b0c0d0e0f");
        assert_eq!(uuid_v4_from([0x00; 16]), "00000000-0000-4000-8000-000000000000");
        assert_eq!(uuid_v4_from([0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
    }

    #[test]
    fn new_session_uuid_is_a_fresh_v4() {
        let re = regex::Regex::new("^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$").unwrap();
        let (a, b) = (new_session_uuid(), new_session_uuid());
        assert!(re.is_match(&a) && re.is_match(&b), "{a} {b}");
        assert_ne!(a, b);
    }

    #[test]
    fn classify_follows_au17_and_the_fast_fail_rule() {
        assert_eq!(classify(&out(143, Some(15), true, 60), false), Exit::Resumable { failed_fast: false });
        assert_eq!(classify(&out(143, None, true, 60), false), Exit::Resumable { failed_fast: false }); // controller M3
        assert_eq!(classify(&out(0, None, true, 60), false), Exit::Resumable { failed_fast: false });
        assert_eq!(classify(&out(129, Some(1), false, 60), false), Exit::Resumable { failed_fast: false });
        assert_eq!(classify(&out(1, None, false, 9), true), Exit::Resumable { failed_fast: true });
        assert_eq!(classify(&out(1, None, false, 10), true), Exit::Ended);
        assert_eq!(classify(&out(0, None, false, 1), true), Exit::Ended);
        assert_eq!(classify(&out(1, None, false, 1), false), Exit::Ended);
        assert_eq!(classify(&out(130, None, false, 1), false), Exit::Ended); // AU73: a real 130 is not a signal
    }

    #[test]
    fn classify_without_a_spawn_is_not_started() {
        // controller M1
        assert_eq!(classify(&not_spawned(12), true), Exit::NotStarted);
        assert_eq!(classify(&not_spawned(13), true), Exit::NotStarted);
        assert_eq!(classify(&not_spawned(13), false), Exit::NotStarted);
    }

    #[test]
    fn record_start_writes_pending_with_the_filtered_launch() {
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        r.dropped_flags = vec!["--old".into()];
        let mut l = Launch::new("claude-code".parse::<Agent>().unwrap());
        l.args = ["--model", "lead", "--resume", "x"].map(String::from).to_vec();
        l.compact = Some("600000".into());
        l.pane_handoff = Some("200k".into());
        l.handoff = Some("100k".into());
        r.handoff = Some("off".into());
        let start = |zs: &str| Start {
            zygo_session: zs.into(),
            agent_session: Some("U1".into()),
            started_at: 7,
            config_dir: Some("/c".into()),
            program: "/b/claude".into(),
            bare_env: false,
        };
        record_start(&mut r, &l, &start("S1"));
        assert_eq!(r.pending, Some(Pending { zygo_session: "S1".into(), agent_session: Some("U1".into()), started_at: 7, ..Default::default() }));
        assert_eq!(r.launch.args, ["--model", "lead"]);
        assert_eq!(r.launch.compact.as_deref(), Some("600000"));
        assert_eq!(r.launch.pane_handoff.as_deref(), Some("200k"));
        assert_eq!(r.launch.handoff.as_deref(), Some("100k"));
        assert_eq!(r.handoff.as_deref(), Some("off"));
        assert!(r.dropped_flags.is_empty()); // D4
        assert_eq!((r.config_dir.clone(), r.program.clone()), (Some("/c".into()), Some("/b/claude".into())));
        assert_eq!((r.zygo_session.clone(), r.state), (None, MemberState::Ended));
        r.dropped_flags = vec!["--agents".into()];
        let saved = r.launch.clone();
        record_start(&mut r, &saved, &start("S2"));
        assert_eq!(r.dropped_flags, ["--agents"]); // D4
        assert_eq!(r.pending.as_ref().unwrap().zygo_session, "S2");
    }

    fn base() -> MemberRecord {
        let mut r = MemberRecord::new("opencode".parse::<Agent>().unwrap());
        r.zygo_session = Some("Z0".into());
        r.agent_session = Some("OLD".into());
        r.state = MemberState::Resumable;
        r.closed_units = vec!["u1".into()];
        r.interrupted = vec![Subagent { agent_id: "a1".into(), agent_type: "t1".into(), ..Default::default() }];
        r.clean_stop = true;
        r.saved_for = Some("Z0".into());
        r.note_pending = true;
        r.pending = Some(Pending { zygo_session: "S1".into(), agent_session: None, started_at: 1, ..Default::default() });
        r
    }

    #[test]
    fn record_exit_commits_without_clears_and_keeps_a_hook_id() {
        // H1 seam b, c, d
        let mut r = base();
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!(
            (r.zygo_session.as_deref(), r.agent_session.as_deref(), r.pending.is_none(), r.state),
            (Some("S1"), Some("OLD"), true, MemberState::Ended)
        );
        assert_eq!(
            (r.closed_units.clone(), r.interrupted.len(), r.clean_stop, r.saved_for.as_deref(), r.note_pending),
            (vec!["u1".to_string()], 1, true, Some("Z0"), true)
        );
        let mut r = base();
        r.pending.as_mut().unwrap().agent_session = Some("NEW".into());
        assert!(record_exit(&mut r, "S1", Exit::Resumable { failed_fast: false }));
        assert_eq!((r.agent_session.as_deref(), r.state), (Some("NEW"), MemberState::Resumable));
        let mut r = base();
        r.pending = None;
        r.zygo_session = Some("S1".into());
        r.agent_session = Some("ses_A".into());
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!((r.agent_session.as_deref(), r.state), (Some("ses_A"), MemberState::Ended));
        let mut r = base();
        let before = r.clone();
        assert!(record_exit(&mut r, "S1", Exit::NotStarted));
        assert_eq!(r, MemberRecord { pending: None, ..before }); // AU60, AU92
    }

    #[test]
    fn record_exit_changes_nothing_for_another_session() {
        // minor 3
        for exit in [Exit::Ended, Exit::Resumable { failed_fast: false }, Exit::NotStarted] {
            let mut r = base(); // pending names S1, zygo_session is Z0
            let before = r.clone();
            assert!(!record_exit(&mut r, "S9", exit));
            assert_eq!(r, before, "{exit:?}");
        }
    }

    #[test] // T§3.2 (W AU92 addition), T§5 "Commit without the lock", T§7 item 4; graph review focus 59
    fn record_exit_first_started_at_is_set_by_the_exit_commit() {
        for exit in [Exit::Ended, Exit::Resumable { failed_fast: false }, Exit::Resumable { failed_fast: true }] {
            let mut r = base(); // pending S1, started_at 1; no first_started_at
            assert!(record_exit(&mut r, "S1", exit));
            assert_eq!((r.pending.is_none(), r.zygo_session.as_deref(), r.first_started_at), (true, Some("S1"), Some(1)), "{exit:?}");
            let mut r = MemberRecord { first_started_at: Some(0), ..base() }; // 0 counts as absent
            assert!(record_exit(&mut r, "S1", exit));
            assert_eq!(r.first_started_at, Some(1), "{exit:?}");
        }
    }

    #[test] // T§3.2 "never changed after it is set", W AU92; graph review focus 59
    fn record_exit_first_started_at_is_kept_by_a_later_commit_and_after_a_hook_commit() {
        let mut r = MemberRecord { first_started_at: Some(100), ..base() }; // a later start: pending started_at 1
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!((r.zygo_session.as_deref(), r.first_started_at), (Some("S1"), Some(100)));
        // a hook already committed S1 and set the field: the exit takes no pending and keeps it
        let mut r = base();
        r.pending = None;
        r.zygo_session = Some("S1".into());
        r.first_started_at = Some(7);
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!((r.state, r.first_started_at), (MemberState::Ended, Some(7)));
    }

    #[test] // T§3.2, T§2.2 (0 is unknown), T§7 item 4; graph review focus 60
    fn record_exit_first_started_at_stays_absent_for_a_zero_start_until_a_later_nonzero_commit() {
        let mut r = base();
        r.pending.as_mut().unwrap().started_at = 0;
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!((r.pending.is_none(), r.first_started_at), (true, None));
        // the next start writes pending (the start write never sets the field), then its exit commit sets it
        record_start_fields(&mut r, &Start { zygo_session: "S2".into(), started_at: 50, ..start() });
        assert_eq!(r.first_started_at, None);
        assert!(record_exit(&mut r, "S2", Exit::Ended));
        assert_eq!(r.first_started_at, Some(50));
    }

    #[test] // T§3.2 "a start that never spawns leaves no trace", T§7 item 4; graph review focus 59
    fn record_exit_first_started_at_not_started_leaves_it_unchanged() {
        let mut r = base();
        assert!(record_exit(&mut r, "S1", Exit::NotStarted));
        assert_eq!((r.pending.is_none(), r.zygo_session.as_deref(), r.first_started_at), (true, Some("Z0"), None));
        let mut r = MemberRecord { first_started_at: Some(5), ..base() };
        assert!(record_exit(&mut r, "S1", Exit::NotStarted));
        assert_eq!(r.first_started_at, Some(5));
    }

    #[cfg(unix)]
    #[test]
    fn effective_config_dir_is_absolute_or_none() {
        let e = |v: &str| Env(vec![("CLAUDE_CONFIG_DIR".into(), v.into())]);
        let w = Path::new("/w");
        assert_eq!(effective_config_dir("claude-code".parse::<Agent>().unwrap(), &e("/a/b"), w), Some(PathBuf::from("/a/b")));
        assert_eq!(effective_config_dir("claude-code".parse::<Agent>().unwrap(), &e("rel"), w), Some(PathBuf::from("/w/rel")));
        assert_eq!(effective_config_dir("claude-code".parse::<Agent>().unwrap(), &e(""), w), None);
        assert_eq!(effective_config_dir("claude-code".parse::<Agent>().unwrap(), &Env::default(), w), None);
    }

    #[test]
    fn exit_lines_are_the_spec_texts() {
        // D7; review round 3 findings 1 and 2
        assert_eq!(
            exit_lines(
                &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
                &out(1, None, false, 1),
                Exit::Resumable { failed_fast: true },
                Some("abc"),
                None,
                None
            ),
            ["zygo: resume of claude session abc failed (exit 1); try: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'"]
        );
        assert_eq!(
            exit_lines(
                &MemberRecord::new("opencode".parse::<Agent>().unwrap()),
                &out(1, None, false, 1),
                Exit::Resumable { failed_fast: true },
                Some("ses_1"),
                Some("ses_1"),
                None
            ),
            ["zygo: resume of opencode session ses_1 failed (exit 1); try: zygo opencode -- --session='ses_1'"]
        );
        assert_eq!(
            exit_lines(&MemberRecord::new("opencode".parse::<Agent>().unwrap()), &out(3, None, false, 60), Exit::Ended, None, Some("ses_1"), None),
            ["zygo: opencode exited 3; agent session ses_1 is kept by the agent; to resume it: zygo opencode -- --session='ses_1'"]
        );
        assert_eq!(
            exit_lines(&MemberRecord::new("claude-code".parse::<Agent>().unwrap()), &out(3, None, false, 60), Exit::Ended, None, Some("abc"), None),
            ["zygo: claude exited 3; agent session abc is kept by the agent; to resume it: env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'"]
        );
        for code in [12, 13] {
            assert_eq!(
                exit_lines(
                    &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
                    &not_spawned(code),
                    Exit::NotStarted,
                    Some("abc"),
                    None,
                    None
                ),
                [format!("zygo: the claude launch failed before the agent started (exit {code})")]
            );
        }
        assert!(exit_lines(
            &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
            &out(0, None, false, 60),
            Exit::Ended,
            None,
            Some("abc"),
            None
        )
        .is_empty());
        assert!(exit_lines(
            &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
            &out(143, None, true, 60),
            Exit::Resumable { failed_fast: false },
            None,
            Some("abc"),
            None
        )
        .is_empty());
        assert!(exit_lines(&MemberRecord::new("claude-code".parse::<Agent>().unwrap()), &out(3, None, false, 60), Exit::Ended, None, None, None)
            .is_empty()); // no saved record (D5)
                          // The prose names the id escaped (C6); the command names it as one shell word.
        assert_eq!(
            exit_lines(&MemberRecord::new("opencode".parse::<Agent>().unwrap()), &out(3, None, false, 60), Exit::Ended, None, Some("s'\n1"), None),
            [r"zygo: opencode exited 3; agent session s'\n1 is kept by the agent; to resume it: zygo opencode -- --session=$'s\'\x0a1'"]
        );
    }

    #[test]
    fn pane_line_names_the_kind_the_workspace_and_the_session() {
        // WS§13 item 1
        assert_eq!(
            pane_line("claude-code".parse::<Agent>().unwrap(), None, Exit::Ended, "app", "zygo-app").as_deref(),
            Some("zygo: claude ended; this pane is now a shell in workspace app (tmux session zygo-app); tmux commands here go to that server")
        );
        assert_eq!(
            pane_line("opencode".parse::<Agent>().unwrap(), None, Exit::Ended, "my-repo", "zygo-my-repo").as_deref(),
            Some("zygo: opencode ended; this pane is now a shell in workspace my-repo (tmux session zygo-my-repo); tmux commands here go to that server")
        );
    }

    #[test]
    fn pane_line_escapes_a_control_character_in_the_name() {
        // WS§13 item 1, WS§6.5 hostile input 5
        assert_eq!(
            pane_line("claude-code".parse::<Agent>().unwrap(), None, Exit::Ended, "a\nb\u{1b}[2J", "zygo-app").as_deref(),
            Some("zygo: claude ended; this pane is now a shell in workspace a\\nb\\u{1b}[2J (tmux session zygo-app); tmux commands here go to that server")
        );
    }

    #[test]
    fn pane_line_is_the_same_for_each_exit_of_a_spawned_agent() {
        // WS§13 item 2, WS-D2: a clean or failed exit, a signal exit, a resume that failed fast
        let k = "opencode".parse::<Agent>().unwrap();
        let ended = pane_line(k, None, Exit::Ended, "app", "zygo-app");
        assert!(ended.is_some());
        assert_eq!(pane_line(k, None, Exit::Resumable { failed_fast: false }, "app", "zygo-app"), ended);
        assert_eq!(pane_line(k, None, Exit::Resumable { failed_fast: true }, "app", "zygo-app"), ended);
    }

    #[test]
    fn pane_line_is_none_for_an_agent_that_was_not_spawned() {
        // WS§13 item 3
        for kind in ["claude-code", "opencode"] {
            assert_eq!(pane_line(kind.parse::<Agent>().unwrap(), None, Exit::NotStarted, "app", "zygo-app"), None);
        }
    }

    #[test]
    fn pane_line_is_none_for_a_hand_start() {
        // WS§13 item 4: a hand-started member has no step 8 (W§8.2)
        let hand = HandJoin { own_session: None, name: None, marker: None, derived: false, resume: None };
        let k = "claude-code".parse::<Agent>().unwrap();
        assert!(pane_line(k, None, Exit::Ended, "app", "zygo-app").is_some());
        for exit in [Exit::Ended, Exit::Resumable { failed_fast: false }, Exit::Resumable { failed_fast: true }, Exit::NotStarted] {
            assert_eq!(pane_line(k, Some(&hand), exit, "app", "zygo-app"), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_resume_command_names_the_config_dir_quoted() {
        // AU61, PW16; review round 2 finding 2, round 3 findings 1-3
        let dir = Path::new("/c c/it's");
        assert_eq!(
            resume_command(&MemberRecord::new("claude-code".parse::<Agent>().unwrap()), "abc", Some(dir)),
            r"CLAUDE_CONFIG_DIR='/c c/it'\''s' zygo claude -- --resume='abc'"
        );
        assert_eq!(
            resume_command(&MemberRecord::new("claude-code".parse::<Agent>().unwrap()), "abc", None),
            "env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'"
        );
        assert_eq!(
            resume_command(&MemberRecord::new("opencode".parse::<Agent>().unwrap()), "ses_1", Some(dir)),
            "zygo opencode -- --session='ses_1'"
        );
        assert_eq!(
            exit_lines(
                &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
                &out(1, None, false, 1),
                Exit::Resumable { failed_fast: true },
                Some("abc"),
                None,
                Some(dir)
            ),
            [r"zygo: resume of claude session abc failed (exit 1); try: CLAUDE_CONFIG_DIR='/c c/it'\''s' zygo claude -- --resume='abc'"]
        );
        assert_eq!(
            exit_lines(
                &MemberRecord::new("claude-code".parse::<Agent>().unwrap()),
                &out(3, None, false, 60),
                Exit::Ended,
                None,
                Some("abc"),
                Some(dir)
            ),
            [
                r"zygo: claude exited 3; agent session abc is kept by the agent; to resume it: CLAUDE_CONFIG_DIR='/c c/it'\''s' zygo claude -- --resume='abc'"
            ]
        );
        // A control byte: `$'…'` with `\xHH`, so the line stays one line and names the true path.
        assert_eq!(
            resume_command(&MemberRecord::new("claude-code".parse::<Agent>().unwrap()), "abc", Some(Path::new("/a\nb"))),
            r"CLAUDE_CONFIG_DIR=$'/a\x0ab' zygo claude -- --resume='abc'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn shell_word_quotes_the_raw_bytes() {
        // review round 3 finding 3
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let w = |b: &[u8]| shell_word(OsStr::from_bytes(b));
        assert_eq!(w(b"/a b"), "'/a b'");
        assert_eq!(w(b"it's"), r"'it'\''s'");
        assert_eq!(w(b""), "''");
        assert_eq!(w(b"a\\b"), r"'a\b'"); // no control byte: a backslash stays as it is in single quotes
        assert_eq!(w(b"/a\nb"), r"$'/a\x0ab'");
        assert_eq!(w(b"\t\x1b"), r"$'\x09\x1b'");
        assert_eq!(w(b"/a\xffb"), r"$'/a\xffb'"); // not UTF-8: the byte as it is
        assert_eq!(w(b"it's\n\\"), r"$'it\'s\x0a\\'"); // in `$'…'`, `'` and `\` are escaped
        assert_eq!(w("a\u{202e}b".as_bytes()), r"$'a\xe2\x80\xaeb'"); // a bidi control (C6) too
        assert_eq!(w("é".as_bytes()), "'é'"); // other UTF-8 as it is
        for b in [&b"/a\nb"[..], b"it's\n\\", b"/a\xffb", b"x\x7fy"] {
            assert!(!w(b).contains(['\n', '\r', '\x7f']), "{:?}", w(b));
        }
    }

    #[test]
    fn pane_id_takes_only_a_tmux_pane_id() {
        let p = |s: &str| pane_id(std::ffi::OsStr::new(s)).map(String::from);
        assert_eq!(p("%0"), Some("%0".into()));
        assert_eq!(p("%1234567890"), Some("%1234567890".into()));
        for bad in ["", "%", "%1x", "1", "%-1", "%12345678901", " %1", "=zygo-app:"] {
            assert_eq!(p(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn own_session_reads_the_session_argument_by_au30() {
        let s = |kind, a: &[&str]| own_session(kind, &a.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--resume", "abc"]), Some("abc".into())); // the printed command, unquoted by the shell
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["-r", "abc", "--model", "m"]), Some("abc".into()));
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--resume=abc"]), Some("abc".into()));
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--session-id", "u-1"]), Some("u-1".into()));
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--resume"]), None); // the picker: no id
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--model", "--resume"]), None); // a flag value is not a flag
        assert_eq!(s("claude-code".parse::<Agent>().unwrap(), &["--", "--resume", "abc"]), None);
        assert_eq!(s("opencode".parse::<Agent>().unwrap(), &["--session=ses_1"]), Some("ses_1".into()));
        assert_eq!(s("opencode".parse::<Agent>().unwrap(), &["-s", "ses_1"]), Some("ses_1".into()));
        assert_eq!(s("opencode".parse::<Agent>().unwrap(), &["--resume", "abc"]), None);
    }

    fn ws_with(members: &[(&str, MemberRecord)]) -> Workspace {
        let mut w = Workspace::new("0123456789abcdef");
        w.phase = Phase::Up;
        for (k, r) in members {
            w.members.insert((*k).into(), r.clone());
        }
        w
    }

    /// The `live` input of [`conflict`] as [`live_session`] gives it when the zygo sessions `ids` are live: the first of
    /// the record's `zygo_session` and `pending.zygo_session` that is one of them.
    fn live_of(ids: &'static [&'static str]) -> impl Fn(&MemberRecord) -> Option<String> {
        move |r: &MemberRecord| {
            r.zygo_session
                .iter()
                .map(String::as_str)
                .chain(r.pending.as_ref().map(|p| p.zygo_session.as_str()))
                .find(|z| ids.contains(z))
                .map(String::from)
        }
    }

    fn rec(state: MemberState, agent: Option<&str>) -> MemberRecord {
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        r.state = state;
        r.agent_session = agent.map(String::from);
        r.zygo_session = Some("01JZZZZZZZZZZZZZZZZZZZZZZZ".into());
        r
    }

    #[test] // M§6, AU84: a name held by another key's record; its own key, a bad stored name and a pane entry with no
            // record hold none (ML-7 review round 1, F2: the owner of a name is the record, as mail reads it)
    fn name_holder_reads_other_keys_by_au84() {
        let mut a = rec(MemberState::Ended, None);
        a.name = Some("elena".into());
        let mut b = rec(MemberState::Ended, None);
        b.name = Some("x_y".into());
        let mut w = ws_with(&[("kaaaaaaaa", a), ("kbbbbbbbb", b)]);
        w.panes.push(Pane { key: "kcccccccc".into(), name: Some("ops".into()), ..Default::default() });
        assert_eq!(name_holder(&w, "kbbbbbbbb", "elena"), Some("kaaaaaaaa".to_string()));
        assert_eq!(name_holder(&w, "kaaaaaaaa", "elena"), None);
        assert_eq!(name_holder(&w, "kaaaaaaaa", "x_y"), None);
        assert_eq!(name_holder(&w, "kaaaaaaaa", "ops"), None);
        assert_eq!(name_holder(&w, "kcccccccc", "ops"), None);
    }

    #[test] // ML-7 review round 1, F4 (AU58): the locked write gives the record the marker name chosen before the lock
    fn hand_join_writes_the_marker_member_name_to_a_replaced_record() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let l = Launch::new("claude-code".parse::<Agent>().unwrap());
        let h = |name: Option<&str>, marker: Option<&str>| HandJoin {
            own_session: None,
            name: name.map(String::from),
            marker: marker.map(String::from),
            derived: false,
            resume: None,
        };
        // `kept` is none: `join` makes a new record, which gets the marker name.
        let mut w = ws_with(&[]);
        hand_join(&mut w, k, &l, &start(), &h(None, Some("elena")), &none).unwrap();
        assert_eq!(w.members[k].name.as_deref(), Some("elena"));
        // A marker with no name: the record has none, also when the replaced record had one.
        let mut old = rec(MemberState::Ended, None);
        old.name = Some("ops".into());
        let mut w = ws_with(&[(k, old)]);
        hand_join(&mut w, k, &l, &start(), &h(None, None), &none).unwrap();
        assert_eq!(w.members[k].name, None);
        // A marker name another key holds under the lock stops the launch and changes nothing.
        let mut other = rec(MemberState::Ended, None);
        other.name = Some("elena".into());
        let mut w = ws_with(&[("kbbbbbbbb", other)]);
        let before = w.clone();
        let e = hand_join(&mut w, k, &l, &start(), &h(None, Some("elena")), &none).unwrap_err();
        assert_eq!(e, HandErr::Stop("zygo: name elena belongs to pane kbbbbbbbb; nothing started".into()));
        assert_eq!(w, before);
    }

    #[test] // ML-8 review round 1, F1 (M§6): a `ws name` between the marker read and the lock wins over the marker
    fn hand_join_keeps_a_rename_made_after_the_marker_was_read() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let l = Launch::new("claude-code".parse::<Agent>().unwrap());
        let mut kept_rec = rec(MemberState::Resumable, Some("abc"));
        kept_rec.name = Some("elena".into());
        let h = |name: Option<&str>| HandJoin {
            own_session: Some("abc".into()),
            name: name.map(String::from),
            marker: Some(name.unwrap_or("old").into()),
            derived: false,
            resume: None,
        };
        let mut w = ws_with(&[(k, kept_rec.clone())]);
        hand_join(&mut w, k, &l, &start(), &h(None), &none).unwrap();
        assert_eq!(w.members[k].name.as_deref(), Some("elena"));
        // With `--name`, the typed name is written, as before.
        let mut w = ws_with(&[(k, kept_rec)]);
        hand_join(&mut w, k, &l, &start(), &h(Some("ops")), &none).unwrap();
        assert_eq!(w.members[k].name.as_deref(), Some("ops"));
    }

    #[test] // the record that `join` keeps: the accepted resume only (review round 2, finding 6(b))
    fn kept_is_the_record_of_its_own_resume_only() {
        let w = ws_with(&[("kaaaaaaaa", rec(MemberState::Resumable, Some("abc")))]);
        assert!(kept(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), Some("abc")).is_some());
        assert!(kept(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), None).is_none());
        assert!(kept(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), Some("xyz")).is_none());
        assert!(kept(&w, "kaaaaaaaa", "opencode".parse::<Agent>().unwrap(), Some("abc")).is_none());
        assert!(kept(&w, "kbbbbbbbb", "claude-code".parse::<Agent>().unwrap(), Some("abc")).is_none());
    }

    #[test]
    fn conflict_follows_au94_and_w_c9() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let live = |_: &MemberRecord| Some("01JLLLLLLLLLLLLLLLLLLLLLLL".to_string());
        let cmd = "env -u CLAUDE_CONFIG_DIR zygo claude -- --resume='abc'";
        let res = Some(Conflict::Resumable { id: "abc".into(), command: cmd.into() });
        assert_eq!(
            conflict(&ws_with(&[(k, rec(MemberState::Resumable, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), None, &none),
            res
        );
        assert_eq!(conflict(&ws_with(&[(k, rec(MemberState::Running, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), None, &none), res);
        assert_eq!(
            conflict(&ws_with(&[(k, rec(MemberState::Resumable, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), Some("abc"), &none),
            None
        ); // the printed resume
        assert_eq!(
            conflict(&ws_with(&[(k, rec(MemberState::Resumable, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), Some("xyz"), &none),
            res
        );
        assert_eq!(conflict(&ws_with(&[(k, rec(MemberState::Ended, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), None, &none), None);
        assert_eq!(conflict(&ws_with(&[(k, rec(MemberState::Resumable, None))]), k, "claude-code".parse::<Agent>().unwrap(), None, &none), None);
        assert_eq!(conflict(&ws_with(&[]), k, "claude-code".parse::<Agent>().unwrap(), None, &none), None);
        assert_eq!(
            conflict(&ws_with(&[(k, rec(MemberState::Ended, Some("abc")))]), k, "claude-code".parse::<Agent>().unwrap(), Some("abc"), &live),
            Some(Conflict::Live { id: "abc".into() })
        );
        assert_eq!(
            conflict(&ws_with(&[(k, rec(MemberState::Ended, None))]), k, "claude-code".parse::<Agent>().unwrap(), None, &live),
            Some(Conflict::Live { id: "01JLLLLLLLLLLLLLLLLLLLLLLL".into() })
        );
        let other = ws_with(&[("kbbbbbbbb", rec(MemberState::Resumable, Some("abc")))]);
        assert_eq!(
            conflict(&other, k, "claude-code".parse::<Agent>().unwrap(), Some("abc"), &none),
            Some(Conflict::OtherKey { id: "abc".into(), other: "kbbbbbbbb".into() })
        );
        let ended = ws_with(&[("kbbbbbbbb", rec(MemberState::Ended, Some("abc")))]);
        assert_eq!(conflict(&ended, k, "claude-code".parse::<Agent>().unwrap(), Some("abc"), &none), None);
        let mut c = rec(MemberState::Resumable, Some("abc"));
        c.config_dir = Some("/c c".into());
        assert_eq!(
            conflict(&ws_with(&[(k, c)]), k, "claude-code".parse::<Agent>().unwrap(), None, &none),
            Some(Conflict::Resumable { id: "abc".into(), command: "CLAUDE_CONFIG_DIR='/c c' zygo claude -- --resume='abc'".into() })
        );
    }

    #[test]
    fn conflict_lines_and_reasons_are_the_spec_texts() {
        let k = "kaaaaaaaa";
        let r = Conflict::Resumable { id: "a\nb".into(), command: "zygo opencode -- --session='x'".into() };
        assert_eq!(
            r.line(k),
            r"zygo: pane kaaaaaaaa holds resumable session a\nb; to resume it: zygo opencode -- --session='x'; or run zygo ws forget-pane kaaaaaaaa"
        );
        assert_eq!(r.reason(k), r"pane kaaaaaaaa holds resumable session a\nb");
        let l = Conflict::Live { id: "abc".into() };
        assert_eq!(l.line(k), "zygo: pane kaaaaaaaa holds session abc, whose launcher is still running; zygo starts no second agent on it");
        assert_eq!(l.reason(k), "pane kaaaaaaaa holds session abc, whose launcher is still running");
        let o = Conflict::OtherKey { id: "abc".into(), other: "kbbbbbbbb".into() };
        assert_eq!(o.line(k), "zygo: agent session abc belongs to pane kbbbbbbbb; resume it in that pane, or run zygo ws forget-pane kbbbbbbbb");
        assert_eq!(o.reason(k), "agent session abc belongs to pane kbbbbbbbb");
    }

    fn start() -> Start {
        Start {
            zygo_session: "S1".into(),
            agent_session: Some("U1".into()),
            started_at: 7,
            config_dir: None,
            program: "/b/claude".into(),
            bare_env: false,
        }
    }

    #[test]
    fn join_writes_one_record_with_every_start_field() {
        // decision 3
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut l = Launch::new("claude-code".parse::<Agent>().unwrap());
        l.args = vec!["--model".into(), "m".into(), "--resume".into(), "x".into()];
        let mut ended = rec(MemberState::Ended, Some("old"));
        ended.overrides = Some(serde_json::json!({"results": false}));
        for w in [ws_with(&[]), ws_with(&[(k, ended)])] {
            let mut w = w;
            join(&mut w, k, &l, &start(), None, &none).unwrap();
            let m = &w.members[k];
            assert_eq!(
                (m.state, m.launch.kind, m.launch.args.clone()),
                (MemberState::Running, "claude-code".parse::<Agent>().unwrap(), vec!["--model".to_string(), "m".to_string()])
            );
            assert_eq!(m.pending, Some(Pending { zygo_session: "S1".into(), agent_session: Some("U1".into()), started_at: 7, ..Default::default() }));
            assert_eq!(
                (m.program.clone(), m.zygo_session.clone(), m.agent_session.clone(), m.overrides.clone()),
                (Some("/b/claude".into()), None, None, None)
            );
        }
        // the accepted resume keeps the record's fields
        let mut keep = rec(MemberState::Resumable, Some("abc"));
        keep.overrides = Some(serde_json::json!({"results": false}));
        let mut w = ws_with(&[(k, keep)]);
        join(&mut w, k, &l, &Start { agent_session: None, ..start() }, Some("abc"), &none).unwrap();
        let m = &w.members[k];
        assert_eq!(
            (m.state, m.agent_session.as_deref(), m.overrides.clone()),
            (MemberState::Running, None, Some(serde_json::json!({"results": false})))
        );
        let pending = m.pending.as_ref().unwrap();
        assert_eq!((pending.zygo_session.as_str(), pending.agent_session.as_deref(), pending.own_session), ("S1", Some("abc"), true));
    }

    #[test]
    fn join_refuses_with_the_reason_and_changes_nothing() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let l = Launch::new("claude-code".parse::<Agent>().unwrap());
        let mut w = ws_with(&[(k, rec(MemberState::Resumable, Some("abc")))]);
        let before = w.clone();
        assert_eq!(join(&mut w, k, &l, &start(), None, &none), Err("pane kaaaaaaaa holds resumable session abc".into()));
        assert_eq!(w, before);
        for (ph, word) in [(Phase::Down, "down"), (Phase::Building, "building"), (Phase::Stopping, "stopping")] {
            let mut w = ws_with(&[]);
            w.phase = ph;
            assert_eq!(join(&mut w, k, &l, &start(), None, &none), Err(format!("a member starts only in phase up or draining, not {word}")));
            assert!(w.members.is_empty());
        }
        let mut w = ws_with(&[]);
        w.phase = Phase::Draining;
        assert!(join(&mut w, k, &l, &start(), None, &none).is_ok());
    }

    #[test] // T§3.2 "a hand start that replaces the record", T§5 hand start row, W§8.4; graph review focus 60
    fn join_first_started_at_is_absent_for_a_replaced_record_and_kept_for_an_accepted_resume() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let l = Launch::new("claude-code".parse::<Agent>().unwrap());
        // replaced: an ended record with no own session argument is removed and made again
        let mut old = rec(MemberState::Ended, Some("old"));
        old.first_started_at = Some(100);
        let mut w = ws_with(&[(k, old)]);
        join(&mut w, k, &l, &start(), None, &none).unwrap();
        assert_eq!((w.members[k].first_started_at, w.members[k].pending.as_ref().map(|p| p.started_at)), (None, Some(7)));
        let mut m = w.members[k].clone();
        assert!(record_exit(&mut m, "S1", Exit::Ended)); // its first commit sets it from this start
        assert_eq!(m.first_started_at, Some(7));
        // kept: the accepted resume of the saved conversation keeps the field
        let mut keep = rec(MemberState::Resumable, Some("abc"));
        keep.first_started_at = Some(100);
        let mut w = ws_with(&[(k, keep)]);
        join(&mut w, k, &l, &Start { agent_session: None, ..start() }, Some("abc"), &none).unwrap();
        assert_eq!((w.members[k].agent_session.as_deref(), w.members[k].first_started_at), (None, Some(100)));
        let pending = w.members[k].pending.as_ref().unwrap();
        assert_eq!((pending.agent_session.as_deref(), pending.own_session), (Some("abc"), true));
    }

    #[test]
    fn live_session_names_the_live_zygo_session() {
        // S9: the rule of Store::live_launcher, state.rs:588-592
        let t = tempfile::tempdir().unwrap();
        let id = "01JLLLLLLLLLLLLLLLLLLLLLLL";
        let d = t.path().join(id);
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("token"), "t").unwrap();
        std::fs::write(d.join("pid"), "1").unwrap();
        let f = std::fs::File::options().read(true).write(true).open(d.join("pid")).unwrap();
        assert!(fs4::FileExt::try_lock(&f).is_ok());
        let mut r = rec(MemberState::Ended, None);
        assert_eq!(live_session(t.path(), &r), None); // zygo_session 01JZZZ… is not live
        r.pending = Some(Pending { zygo_session: id.into(), ..Default::default() });
        assert_eq!(live_session(t.path(), &r), Some(id.into()));
        r.pending = Some(Pending { zygo_session: "../x".into(), ..Default::default() });
        assert_eq!(live_session(t.path(), &r), None);
    }

    #[test]
    fn zygo_binary_is_the_canonical_path_read_before_else_current_exe() {
        // A1: the rule of ws run (M5)
        assert_eq!(zygo_binary(&Ok(PathBuf::from("/opt/zygo/bin/zygo"))), PathBuf::from("/opt/zygo/bin/zygo"));
        let failed: std::io::Result<PathBuf> = Err(std::io::Error::other("gone"));
        assert_eq!(zygo_binary(&failed), std::env::current_exe().unwrap());
    }

    #[test]
    fn conflict_reads_pending_agent_sessions_and_the_kind() {
        // diff review round 2, findings 1 and 2
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let cc = "claude-code".parse::<Agent>().unwrap();
        let other = |id: &str| Some(Conflict::OtherKey { id: id.into(), other: "kbbbbbbbb".into() });
        // W-C9: an own session that another key's start wrote as `pending.agent_session` (not committed yet).
        let mut p = rec(MemberState::Running, None);
        p.pending = Some(Pending { zygo_session: "S9".into(), agent_session: Some("abc".into()), ..Default::default() });
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", p.clone())]), k, cc, Some("abc"), &live_of(&["S9"])), other("abc"));
        // Round 3, finding 5: a pending id whose launcher is not live (a stale start) does not hold it; a live launcher
        // of the committed session is not the launcher of that start.
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", p.clone())]), k, cc, Some("abc"), &none), None);
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", p.clone())]), k, cc, Some("abc"), &live_of(&["01JZZZZZZZZZZZZZZZZZZZZZZZ"])), None);
        // A committed id holds it with no live launcher.
        let mut c = rec(MemberState::Resumable, Some("abc"));
        c.pending = None;
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", c)]), k, cc, Some("abc"), &none), other("abc"));
        p.state = MemberState::Ended;
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", p)]), k, cc, Some("abc"), &live_of(&["S9"])), None);
        // AU94: the own session of a record of another agent kind is not the printed resume.
        let mut oc = MemberRecord::new("opencode".parse::<Agent>().unwrap());
        oc.state = MemberState::Resumable;
        oc.agent_session = Some("ses_1".into());
        assert_eq!(
            conflict(&ws_with(&[(k, oc.clone())]), k, cc, Some("ses_1"), &none),
            Some(Conflict::Resumable { id: "ses_1".into(), command: "zygo opencode -- --session='ses_1'".into() })
        );
        assert_eq!(conflict(&ws_with(&[(k, oc.clone())]), k, "opencode".parse::<Agent>().unwrap(), Some("ses_1"), &none), None);
        // W-C9 across kinds.
        assert_eq!(conflict(&ws_with(&[("kbbbbbbbb", oc)]), k, cc, Some("ses_1"), &none), other("ses_1"));
    }

    #[test]
    fn join_writes_the_own_session_as_pending_agent_session() {
        // diff review round 2, finding 1
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut l = Launch::new("claude-code".parse::<Agent>().unwrap());
        l.args = vec!["--resume".into(), "X1".into()];
        let mut w = ws_with(&[]);
        join(&mut w, k, &l, &Start { agent_session: None, ..start() }, Some("X1"), &none).unwrap();
        let m = &w.members[k];
        assert_eq!(m.pending.as_ref().and_then(|p| p.agent_session.as_deref()), Some("X1"));
        assert!(m.launch.args.is_empty()); // AU30: the session argument is not saved
        let mut w = ws_with(&[]);
        join(&mut w, k, &Launch::new("claude-code".parse::<Agent>().unwrap()), &start(), None, &none).unwrap();
        assert_eq!(w.members[k].pending.as_ref().and_then(|p| p.agent_session.as_deref()), Some("U1"));
        // the pre-assign
    }

    #[test]
    fn join_keeps_the_saved_launch_and_kind_only_for_its_own_resume() {
        // diff review round 2, findings 2 and 6(b)
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut saved = rec(MemberState::Resumable, Some("abc"));
        saved.launch.profile = Some("p1".into());
        saved.launch.compact = Some("600k".into());
        saved.launch.args = vec!["--model".into(), "m".into()];
        saved.dropped_flags = vec!["--agents".into()];
        let mut hand = Launch::new("claude-code".parse::<Agent>().unwrap());
        hand.profile = Some("p1".into());
        hand.compact = Some("600k".into());
        hand.args = vec!["--resume".into(), "abc".into()];
        let mut w = ws_with(&[(k, saved.clone())]);
        join(&mut w, k, &hand, &Start { agent_session: None, ..start() }, Some("abc"), &none).unwrap();
        let m = &w.members[k];
        assert_eq!((&m.launch, &m.dropped_flags), (&saved.launch, &saved.dropped_flags));
        assert_eq!((m.state, m.program.clone()), (MemberState::Running, Some("/b/claude".into())));
        // An `ended` record of another kind with that id is replaced, not kept.
        let mut oc = MemberRecord::new("opencode".parse::<Agent>().unwrap());
        oc.agent_session = Some("abc".into());
        oc.overrides = Some(serde_json::json!({"results": false}));
        let mut w = ws_with(&[(k, oc)]);
        join(&mut w, k, &hand, &Start { agent_session: None, ..start() }, Some("abc"), &none).unwrap();
        let m = &w.members[k];
        assert_eq!((m.launch.kind, m.agent_session.clone(), m.overrides.clone()), ("claude-code".parse::<Agent>().unwrap(), None, None));
    }

    #[test] // FIX-24 D1, W§7.2: events_off comes from the arguments of the start that runs, before the AU30 filter
    fn record_start_sets_events_off_from_the_arguments_of_this_start() {
        let cases: [(Agent, &[&str], bool, &[&str]); 6] = [
            // OC-8 (V§6.3.5): OpenCode 2 events are never off; `--attach` is a Remove row (D61 aa), `--pure` is unlisted
            ("opencode".parse::<Agent>().unwrap(), &["attach", "http://h"], false, &[]),
            ("opencode".parse::<Agent>().unwrap(), &["run", "--attach", "http://h"], false, &[]),
            ("opencode".parse::<Agent>().unwrap(), &["--pure"], false, &["--pure"]),
            ("opencode".parse::<Agent>().unwrap(), &["--prompt", "attach"], false, &[]),
            ("claude-code".parse::<Agent>().unwrap(), &["--bare"], true, &["--bare"]),
            ("claude-code".parse::<Agent>().unwrap(), &["attach"], false, &[]),
        ];
        for (kind, a, want_off, want_args) in cases {
            let mut r = MemberRecord::new(kind);
            let mut l = Launch::new(kind);
            l.args = a.iter().map(|s| s.to_string()).collect();
            record_start(&mut r, &l, &start());
            assert_eq!(
                (r.launch.events_off, r.launch.args.clone()),
                (want_off, want_args.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                "{kind:?} {a:?}"
            );
            // The `ws run` start of the saved launch: the TUI runs for a saved `attach` or `run --attach` (P12).
            let saved = r.launch.clone();
            record_start(&mut r, &saved, &start());
            assert_eq!(r.launch.events_off, args::events_off(kind, &saved.args), "ws run start of {kind:?} {a:?}");
            let want_restart = matches!(a.first().copied(), Some("--bare"));
            assert_eq!(r.launch.events_off, want_restart, "ws run start of {kind:?} {a:?}");
        }
    }

    #[test] // FIX-24 diff review round 2, finding 4: both start writes take bare mode from the start's environment
    fn start_writes_take_bare_mode_from_the_environment() {
        let bare = Start { bare_env: true, ..start() };
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        record_start(&mut r, &Launch::new("claude-code".parse::<Agent>().unwrap()), &bare);
        assert!(r.launch.events_off, "record_start");
        assert!(r.launch.args.is_empty());
        record_start(&mut r, &Launch::new("claude-code".parse::<Agent>().unwrap()), &start());
        assert!(!r.launch.events_off, "computed again without it");
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut w = ws_with(&[(k, rec(MemberState::Resumable, Some("abc")))]);
        let mut hand = Launch::new("claude-code".parse::<Agent>().unwrap());
        hand.args = vec!["--resume".into(), "abc".into()];
        join(&mut w, k, &hand, &Start { agent_session: None, ..bare }, Some("abc"), &none).unwrap();
        assert!(w.members[k].launch.events_off, "join, accepted resume");
    }

    #[test] // FIX-24 diff review round 2, finding 2: the D4 compare ignores events_off, so dropped_flags stays
    fn dropped_flags_survive_an_events_off_change() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut saved = rec(MemberState::Resumable, Some("abc"));
        saved.launch.args = vec!["--model".into(), "m".into()];
        saved.dropped_flags = vec!["--agents".into()];
        let mut w = ws_with(&[(k, saved)]);
        let mut hand = Launch::new("claude-code".parse::<Agent>().unwrap());
        hand.args = vec!["--bare".into(), "--resume".into(), "abc".into()];
        join(&mut w, k, &hand, &Start { agent_session: None, ..start() }, Some("abc"), &none).unwrap();
        assert!(w.members[k].launch.events_off, "the hand resume typed --bare");
        assert_eq!(w.members[k].dropped_flags, ["--agents"], "after the hand resume");
        // The `ws run` start of the saved launch (no --bare in it).
        let r = w.members.get_mut(k).unwrap();
        let l = r.launch.clone();
        record_start(r, &l, &start());
        assert!(!r.launch.events_off, "the ws run start has no --bare");
        assert_eq!(r.dropped_flags, ["--agents"], "after the ws run start");
    }

    #[test] // FIX-24 D1, D5: a value that another zygo left is computed again at the start
    fn record_start_computes_events_off_again_over_a_stale_value() {
        let l: Launch = serde_json::from_value(serde_json::json!({"kind": "opencode", "events_off": true})).unwrap();
        let mut r = MemberRecord::new("opencode".parse::<Agent>().unwrap());
        record_start(&mut r, &l, &start());
        assert!(!r.launch.events_off);
        assert!(serde_json::to_value(&r.launch).unwrap().get("events_off").is_none());
    }

    #[test] // FIX-24 D1, AU94, W§8.4: the accepted resume keeps the saved launch; events_off follows the typed arguments
    fn join_sets_events_off_from_the_typed_arguments_of_an_accepted_resume() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        fn oc_saved(args: &[&str], off: bool) -> MemberRecord {
            let mut r = MemberRecord::new("opencode".parse::<Agent>().unwrap());
            r.state = MemberState::Resumable;
            r.agent_session = Some("ses_1".into());
            r.zygo_session = Some("01JZZZZZZZZZZZZZZZZZZZZZZZ".into());
            r.launch.args = args.iter().map(|s| s.to_string()).collect();
            r.launch.events_off = off;
            r
        }
        let mut hand = Launch::new("opencode".parse::<Agent>().unwrap());
        // Typed --pure at the resume of a member saved without it.
        let mut w = ws_with(&[(k, oc_saved(&["--model", "m"], false))]);
        hand.args = vec!["--pure".into(), "--session".into(), "ses_1".into()];
        join(&mut w, k, &hand, &Start { agent_session: None, ..start() }, Some("ses_1"), &none).unwrap();
        assert!(!w.members[k].launch.events_off, "typed --pure: OpenCode 2 events are never off (V§6.3.5)");
        assert_eq!(w.members[k].launch.args, ["--model", "m"], "the saved launch stays");
        // The reverse: a member saved with --pure, resumed by hand without it.
        let mut w = ws_with(&[(k, oc_saved(&["--pure"], true))]);
        hand.args = vec!["--session".into(), "ses_1".into()];
        join(&mut w, k, &hand, &Start { agent_session: None, ..start() }, Some("ses_1"), &none).unwrap();
        assert!(!w.members[k].launch.events_off, "no typed --pure");
        assert_eq!(w.members[k].launch.args, ["--pure"], "the saved launch stays");
    }

    /// A saved launch with every value that changes a launch (AU45, AU61).
    fn saved(kind: Agent) -> MemberRecord {
        let mut r = MemberRecord::new(kind);
        r.launch.profile = Some("p 1".into());
        r.launch.server = Some("http://127.0.0.1:8080/x".into());
        r.launch.yolo = true;
        r.launch.compact = Some("600k".into());
        r.launch.args = vec!["--model".into(), "m".into()];
        r
    }

    #[test]
    fn the_resume_command_reproduces_the_ws_run_launch() {
        // diff review round 3, findings 1-4; AU61
        let mut r = saved("claude-code".parse::<Agent>().unwrap());
        let flags_with_profile = "--profile 'p 1' --server 'http://127.0.0.1:8080/x'";
        let tail = "--yolo -- --resume='abc' '--model' 'm'";
        assert_eq!(resume_command(&r, "abc", None), format!("env -u CLAUDE_CONFIG_DIR zygo claude {flags_with_profile} --compact '600k' {tail}"));
        // A pool member's pins have no flag (A§5.8) and pool launches never apply a profile, so `--profile` is omitted.
        r.launch.pool = true;
        let flags = "--server 'http://127.0.0.1:8080/x'";
        assert_eq!(resume_command(&r, "abc", None), format!("env -u CLAUDE_CONFIG_DIR zygo claude {flags} --compact '600k' {tail}"));
        // The effective compaction (AU32, `ws::effective_compact`): `cleared` gives no flag, as `ws run` gives none.
        r.compact = Some(CompactOverride::Cleared);
        assert_eq!(resume_command(&r, "abc", None), format!("env -u CLAUDE_CONFIG_DIR zygo claude {flags} {tail}"));
        r.compact = Some(CompactOverride::Set("800k".into()));
        assert_eq!(resume_command(&r, "abc", None), format!("env -u CLAUDE_CONFIG_DIR zygo claude {flags} --compact '800k' {tail}"));
        // The saved server as it is (W-C7: the state holds no user info, so there is nothing to mask).
        r.launch.server = Some("https://u:p@h/x?token=1".into());
        assert!(resume_command(&r, "abc", None).contains(" --server 'https://u:p@h/x?token=1' "), "{}", resume_command(&r, "abc", None));
        // OpenCode: the session after `run`, where the launcher puts it.
        let mut o = saved("opencode".parse::<Agent>().unwrap());
        o.launch.args = vec!["run".into(), "--model".into(), "m".into()];
        assert_eq!(
            resume_command(&o, "ses_1", None),
            "zygo opencode --profile 'p 1' --server 'http://127.0.0.1:8080/x' --compact '600k' --yolo -- 'run' --session='ses_1' '--model' 'm'"
        );
    }

    #[test]
    fn an_own_session_pending_id_commits_only_through_a_hook() {
        // diff review round 3, finding 6
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut w = ws_with(&[]);
        join(&mut w, k, &Launch::new("claude-code".parse::<Agent>().unwrap()), &Start { agent_session: None, ..start() }, Some("typo"), &none)
            .unwrap();
        let typed = w.members[k].clone();
        let p = typed.pending.clone().unwrap();
        assert_eq!((p.agent_session.as_deref(), p.own_session), (Some("typo"), true));
        let mut w = ws_with(&[]);
        join(&mut w, k, &Launch::new("claude-code".parse::<Agent>().unwrap()), &start(), None, &none).unwrap();
        assert!(!w.members[k].pending.as_ref().unwrap().own_session); // a pre-assign
        for exit in [Exit::Ended, Exit::Resumable { failed_fast: false }] {
            let mut r = typed.clone();
            assert!(record_exit(&mut r, "S1", exit));
            assert_eq!((r.zygo_session.as_deref(), r.agent_session.as_deref(), r.pending.is_none()), (Some("S1"), None, true), "{exit:?}");
            assert!(exit_lines(&r, &out(1, None, false, 60), exit, None, r.agent_session.as_deref(), None).is_empty(), "{exit:?}");
        }
        // A kept record's committed id stays.
        let mut r = typed.clone();
        r.agent_session = Some("abc".into());
        assert!(record_exit(&mut r, "S1", Exit::Ended));
        assert_eq!(r.agent_session.as_deref(), Some("abc"));
        // A state file of an older zygo reads as `false`; `false` is not written.
        let old: Pending = serde_json::from_str(r#"{"zygo_session":"S","started_at":1}"#).unwrap();
        assert!(!old.own_session);
        assert!(!serde_json::to_string(&old).unwrap().contains("own_session"));
    }

    #[test]
    fn undo_start_restores_only_the_exact_written_record() {
        // diff review round 3, finding 12
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut old = rec(MemberState::Ended, Some("old"));
        old.overrides = Some(serde_json::json!({"results": false}));
        let started = |members: &[(&str, MemberRecord)]| {
            let mut w = ws_with(members);
            join(&mut w, k, &Launch::new("claude-code".parse::<Agent>().unwrap()), &start(), None, &none).unwrap();
            let written = w.members[k].clone();
            (w, written)
        };
        let (mut w, written) = started(&[(k, old.clone())]);
        assert!(undo_start(&mut w, k, &written, Some(old.clone())));
        assert_eq!(w.members[k], old);
        let (mut w, written) = started(&[]);
        assert!(undo_start(&mut w, k, &written, None));
        assert!(!w.members.contains_key(k));
        // Another write came between: only this start's `pending` goes, nothing is put back.
        let (mut w, written) = started(&[(k, old.clone())]);
        w.members.get_mut(k).unwrap().overrides = Some(serde_json::json!({"results": true}));
        let mut want = w.members[k].clone();
        want.pending = None;
        assert!(undo_start(&mut w, k, &written, Some(old.clone())));
        assert_eq!(w.members[k], want);
        // The record of another start: no change.
        let (mut w, written) = started(&[]);
        w.members.get_mut(k).unwrap().pending.as_mut().unwrap().zygo_session = "S2".into();
        let before = w.clone();
        assert!(!undo_start(&mut w, k, &written, Some(old.clone())));
        assert_eq!(w, before);
    }

    #[test] // T§3.2 "a start that never spawns leaves no trace", T§7 item 4; RT-1 review round 1
    fn undo_start_first_started_at_comes_back_after_a_replaced_start_that_never_spawns() {
        let k = "kaaaaaaaa";
        let none = |_: &MemberRecord| None;
        let mut old = rec(MemberState::Ended, Some("old"));
        old.first_started_at = Some(100);
        let mut w = ws_with(&[(k, old.clone())]);
        join(&mut w, k, &Launch::new("claude-code".parse::<Agent>().unwrap()), &start(), None, &none).unwrap();
        let written = w.members[k].clone();
        assert_eq!(written.first_started_at, None); // the hand start replaced the record
        assert!(undo_start(&mut w, k, &written, Some(old.clone())));
        assert_eq!(w.members[k].first_started_at, Some(100));
        assert_eq!(w.members[k], old);
    }

    #[test]
    fn first_pin_sets_only_an_absent_pin() {
        // R§7.4 bullet 2 (rewritten), R§12 row
        let p1 = Pin::new("1".repeat(40), "a".repeat(64));
        let p2 = Pin::new("2".repeat(40), "b".repeat(64));
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        first_pin(&mut r, None);
        assert_eq!(r.launch.definition, None);
        first_pin(&mut r, Some(&p1));
        assert_eq!(r.launch.definition.as_ref(), Some(&p1));
        first_pin(&mut r, Some(&p2));
        assert_eq!(r.launch.definition.as_ref(), Some(&p1));
        first_pin(&mut r, None);
        assert_eq!(r.launch.definition.as_ref(), Some(&p1));
    }

    #[test]
    fn kept_pin_is_the_pin_of_the_kept_record_only() {
        // R§7.4 bullet 2 (rewritten): a hand resume, AU94
        let p = Pin::new("1".repeat(40), "a".repeat(64));
        let mut kept_rec = rec(MemberState::Resumable, Some("abc"));
        kept_rec.launch.definition = Some(p.clone());
        let w = ws_with(&[("kaaaaaaaa", kept_rec)]);
        assert_eq!(kept_pin(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), Some("abc")), Some(p));
        assert_eq!(kept_pin(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), None), None);
        assert_eq!(kept_pin(&w, "kaaaaaaaa", "claude-code".parse::<Agent>().unwrap(), Some("xyz")), None);
        assert_eq!(kept_pin(&w, "kaaaaaaaa", "opencode".parse::<Agent>().unwrap(), Some("abc")), None);
        assert_eq!(kept_pin(&w, "kbbbbbbbb", "claude-code".parse::<Agent>().unwrap(), Some("abc")), None);
    }

    #[test]
    fn record_start_keeps_the_job_and_pin_of_the_saved_launch() {
        // R§9.3 effect 2, R§7.4 bullet 2; the WD-8 note
        let p = Pin::new("1".repeat(40), "a".repeat(64));
        let mut r = MemberRecord::new("claude-code".parse::<Agent>().unwrap());
        r.launch.job = Some("worker".into());
        r.launch.definition = Some(p.clone());
        let saved = r.launch.clone();
        record_start(&mut r, &saved, &start());
        assert_eq!((r.launch.job.as_deref(), r.launch.definition.as_ref()), (Some("worker"), Some(&p)));
        assert!(r.dropped_flags.is_empty());
    }

    /// The `Paths` of a scratch home `t`.
    fn scratch_paths(t: &Path) -> Paths {
        Paths {
            config_file: t.join("config.toml"),
            cache_dir: t.join("cache"),
            data_dir: t.join("data"),
            sessions_dir: t.join("cache/sessions"),
            marketplaces_dir: t.join("cache/marketplaces"),
            plugin_store: t.join("data/plugins"),
            approvals_file: t.join("data/approvals.toml"),
            usage_db: t.join("data/usage.db"),
        }
    }

    const NOT_IN: &str = "zygo: this session is not in the workspace: ";

    #[cfg(unix)]
    #[test] // E§5.1 step 3, E AU15: no repository is a plain launch with no line; a checkout is a direct member
    fn enlist_direct_start_outside_git_is_plain_with_no_line() {
        let t = tempfile::tempdir().unwrap();
        let p = scratch_paths(t.path());
        let plain = t.path().join("plain");
        std::fs::create_dir(&plain).unwrap();
        // `direct_start` runs git with the environment of the test process, which the test does not change: a scratch
        // folder inside a checkout (a TMPDIR in a repository, or GIT_DIR set) makes no "outside git" case, so say so.
        let above = std::process::Command::new("git").args(["rev-parse", "--show-toplevel"]).current_dir(&plain).output().unwrap();
        assert!(!above.status.success(), "the scratch folder {} is inside a git checkout; set TMPDIR outside one", plain.display());
        assert_eq!(direct_start(&plain, OsStr::new("git"), &p, false), Direct::Plain);
        // E§8: with `--name`, the launch stops.
        assert_eq!(direct_start(&plain, OsStr::new("git"), &p, true), Direct::Stop(zygo_workspace::enlist::NAME_NEEDS_REPO.to_string()));
        // A checkout: the found checkout, and no state seen.
        let repo = t.path().join("app");
        std::fs::create_dir(&repo).unwrap();
        let o = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CEILING_DIRECTORIES", t.path())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap();
        assert!(o.status.success());
        let repo = repo.canonicalize().unwrap();
        let Direct::Enlist(f) = direct_start(&repo, OsStr::new("git"), &p, false) else { panic!("not a direct member") };
        assert_eq!((f.top.clone(), f.main_root.clone(), f.common_dir.clone(), f.state_seen), (repo.clone(), repo.clone(), repo.join(".git"), false));
    }

    #[cfg(unix)]
    #[test] // E§8: git that is not found gives the line, and a plain launch
    fn enlist_direct_start_git_not_found_gives_the_line() {
        let t = tempfile::tempdir().unwrap();
        let p = scratch_paths(t.path());
        let git = t.path().join("no-such-git");
        assert_eq!(direct_start(t.path(), git.as_os_str(), &p, false), Direct::PlainSaid(format!("{NOT_IN}git not found")));
    }

    #[cfg(unix)]
    #[test] // E§8: a git call that fails gives the line with the reason of `find_checkout`
    fn enlist_direct_start_git_failure_gives_the_line() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let p = scratch_paths(t.path());
        let git = t.path().join("git");
        std::fs::write(&git, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let Direct::PlainSaid(line) = direct_start(t.path(), git.as_os_str(), &p, false) else { panic!("no line") };
        assert!(line.starts_with(&format!("{NOT_IN}git worktree list failed")), "{line}");
    }

    #[test] // E§8, D-e: a git call that passes 5 s gives the line (the text of `find_checkout`; no clock in the test)
    fn enlist_direct_start_timeout_text_gives_the_line() {
        let e = up::Exit { code: 1, message: "git worktree list timed out".into() };
        assert_eq!(direct_failure(&e, false), Direct::PlainSaid(format!("{NOT_IN}git worktree list timed out")));
        // A control character of the reason is escaped (C6).
        let e = up::Exit { code: 1, message: "git worktree list failed: a\u{1b}b".into() };
        assert_eq!(direct_failure(&e, false), Direct::PlainSaid(format!("{NOT_IN}git worktree list failed: {}", zygo_core::esc("a\u{1b}b"))));
    }

    #[test] // E§8: with `--name` each failure stops the launch, with `; nothing started`
    fn enlist_direct_start_named_failure_stops_with_nothing_started() {
        let e = up::Exit { code: 1, message: "git not found".into() };
        assert_eq!(direct_failure(&e, true), Direct::Stop(format!("{NOT_IN}git not found; nothing started")));
        let e = up::Exit { code: 2, message: "not a git repository".into() };
        assert_eq!(direct_failure(&e, true), Direct::Stop(zygo_workspace::enlist::NAME_NEEDS_REPO.to_string()));
        assert_eq!(direct_failure(&e, false), Direct::Plain);
    }

    /// The session callback of [`launch`] fills the slot of the update check's log, then runs the callback it wraps
    /// once and gives back its result (D35).
    #[test]
    fn the_session_callback_wrapper_fills_the_slot_and_calls_the_old_one() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let t = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(t.path().join("s1"));
        let env = Env(Vec::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = calls.clone();
        let slot: Arc<Mutex<Option<SessionDir>>> = Arc::default();
        let cb = fill_slot(
            slot.clone(),
            Some(Box::new(move |_, _, _, _, _| {
                seen.fetch_add(1, Ordering::SeqCst);
                anyhow::bail!("inner failed")
            })),
        );
        let e = cb(&sd, "s1", Path::new("agent"), None, &env).unwrap_err();
        assert_eq!(e.to_string(), "inner failed");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(slot.lock().unwrap().as_ref().map(|d| d.root.clone()), Some(sd.root.clone()));

        let slot: Arc<Mutex<Option<SessionDir>>> = Arc::default();
        fill_slot(slot.clone(), None)(&sd, "s1", Path::new("agent"), None, &env).unwrap();
        assert!(slot.lock().unwrap().is_some());
    }

    /// UP-7, K§6.5.4 "Check": the check of a launch carries the client checks of the user config: none by default (each
    /// fact `true`), and `client_checks` of the loaded config when a user sets `announce = true` for each client.
    #[test]
    fn the_update_check_of_a_launch_carries_the_client_checks_of_the_user_config() {
        let t = tempfile::tempdir().unwrap();
        let paths = scratch_paths(t.path());
        let slot: Arc<Mutex<Option<SessionDir>>> = Arc::default();
        let env = Env(vec![(OsString::from("ZYGO_RELEASE_BASE"), OsString::from("http://127.0.0.1:1"))]);
        assert!(update_check_of(&paths, &env, slot.clone()).unwrap().clients.is_empty());
        let text: String = Agent::ALL.iter().map(|a| format!("[update.clients.{}]\nannounce = true\n", a.spec().id)).collect();
        std::fs::write(&paths.config_file, text).unwrap();
        let cfg = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).unwrap().config;
        let c = update_check_of(&paths, &env, slot).unwrap();
        assert!(!c.clients.is_empty());
        assert_eq!(c.clients, zygo_launch::update_check::client_checks(&cfg));
    }

    /// Under `test-hooks` a launch with no `ZYGO_RELEASE_BASE` starts no update check (D35); with it, the check has the
    /// fixture base, follows the opt-out, and logs only while the slot holds a session directory.
    #[test]
    fn the_update_check_of_a_launch_needs_a_release_base_under_test_hooks() {
        let t = tempfile::tempdir().unwrap();
        let paths = scratch_paths(t.path());
        let slot: Arc<Mutex<Option<SessionDir>>> = Arc::default();
        assert!(update_check_of(&paths, &Env(Vec::new()), slot.clone()).is_none());

        let base = |extra: &[(&str, &str)]| {
            let mut v = vec![(OsString::from("ZYGO_RELEASE_BASE"), OsString::from("http://127.0.0.1:1"))];
            v.extend(extra.iter().map(|(k, x)| (OsString::from(k), OsString::from(x))));
            Env(v)
        };
        let c = update_check_of(&paths, &base(&[]), slot.clone()).unwrap();
        assert_eq!(c.release_base, "http://127.0.0.1:1");
        assert_eq!(c.cache_dir, paths.cache_dir);
        assert!(c.enabled);
        assert!(!update_check_of(&paths, &base(&[("ZYGO_NO_UPDATE_CHECK", "1")]), slot.clone()).unwrap().enabled);

        (c.log)("update check: failed: before");
        let sd = SessionDir::new(t.path().join("s1"));
        sd.create().unwrap();
        assert!(!sd.log().exists());
        *slot.lock().unwrap() = Some(sd.clone());
        (c.log)("update check: failed: during");
        let text = std::fs::read_to_string(sd.log()).unwrap();
        assert!(text.contains("update check: failed: during"), "{text}");
        assert!(!text.contains("before"), "{text}");
    }

    #[test]
    fn member_callback_replays_learn_capture_override_to_proxy() {
        let t = tempfile::tempdir().unwrap();
        let paths = scratch_paths(t.path());
        std::fs::create_dir_all(paths.workspaces_dir()).unwrap();
        let m = zygo_config::load(&zygo_config::LoadContext { paths: paths.clone(), repo: None, team: None }).unwrap();
        let h = zygo_proxy::Proxy::start_local(Arc::new(m)).unwrap();
        let g = h
            .create_session(zygo_proxy::session::SessionRequest {
                agent: "claude-code".parse().unwrap(),
                agent_version: "2.1.328".into(),
                profile: None,
                mode: zygo_proxy::session::LaunchMode::Key,
                repo: None,
                work: None,
                pane_learn_capture: None,
                learn_capture: None,
                stored_values: vec![],
                known_plugins: Default::default(),
                plugin_set: None,
            })
            .unwrap();
        let sd = SessionDir::new(paths.sessions_dir.join(&g.session));
        sd.create().unwrap();
        sd.write_token(&g.token).unwrap();
        std::fs::write(sd.url(), h.url().as_str()).unwrap();

        let ws_id = "0123456789abcdef".to_string();
        let store = Store::open(&paths, &ws_id);
        store
            .update(Duration::from_secs(1), &mut |ws| {
                ws.name = "repo".into();
                ws.tmux_session = "zygo-repo".into();
                let mut rec = MemberRecord::new("claude-code".parse().unwrap());
                rec.overrides = Some(serde_json::json!({"learn_capture": true}));
                ws.members.insert("kaaaaaaaa".into(), rec);
                Ok(())
            })
            .unwrap();

        let cb = Callback {
            paths: paths.clone(),
            ws_id,
            pane: "kaaaaaaaa".into(),
            store,
            launch: Launch::new("claude-code".parse().unwrap()),
            hand: None,
            selected: None,
            pre: None,
            config_dir: None,
            seen: Arc::default(),
            previous: Arc::default(),
            written: Arc::default(),
            pin_out: Arc::default(),
        };
        cb.run(&sd, &g.session, Path::new("/bin/claude"), &Env::default()).unwrap();
        assert!(h.session(&g.session).unwrap().learn_capture(), "Callback must replay overrides.learn_capture to proxy");
    }

    #[test]
    fn is_hand_resume_excludes_fresh_session_id() {
        let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let cc: Agent = "claude-code".parse().unwrap();
        let oc: Agent = "opencode".parse().unwrap();
        let agy: Agent = "agy".parse().unwrap();
        assert!(is_hand_resume(cc, &s(&["--resume", "abc"])));
        assert!(is_hand_resume(cc, &s(&["-r", "abc"])));
        assert!(!is_hand_resume(cc, &s(&["--session-id", "u-1"])));
        assert!(!is_hand_resume(cc, &s(&[])));
        assert!(is_hand_resume(oc, &s(&["--session", "ses_1"])));
        assert!(is_hand_resume(oc, &s(&["-s", "ses_1"])));
        assert!(!is_hand_resume(oc, &s(&[])));
        assert!(is_hand_resume(agy, &s(&["--conversation", "conv-1"])));
        assert!(is_hand_resume(agy, &s(&["-r", "conv-1"])));
        assert!(is_hand_resume(agy, &s(&["--resume", "conv-1"])));
        assert!(!is_hand_resume(agy, &s(&[])));
    }
}
