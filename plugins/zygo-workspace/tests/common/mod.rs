//! The shared fixture of the plugin hook tests (PH-23): the member session, the state, the clock, the spawner of the
//! `zygo` children and the recording turn-end wake. The hook is `zygo_workspace::hook::run` with its `Inputs`.
//!
//! The wake of a real `TmuxTurnWake` (`turn_wake_with`, the AU26 idle rule through the proxy status, the tmux sends)
//! is not modelled here: no rule of the hook dispatch needs it, and the recording wake sees each call that the hook
//! makes (the `Fake` of `tool.rs` is a `Host` of the tool, not a `Multiplexer`).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use tempfile::TempDir;
use zygo_workspace::activity::{self, Activity};
use zygo_workspace::hook::{self, Clock, Env, Inputs, Spawner, TurnWake};
use zygo_workspace::mail::wake::Outcome;
use zygo_workspace::state::{MemberRecord, MemberState, Pending, Phase, Store, Workspace};
use zygo_workspace::zc::{Config, MailConfig};
use zygo_workspace::zcore::paths::Paths;
use zygo_workspace::zcore::session_dir::SessionDir;
use zygo_workspace::zcore::Agent;

pub const ID: &str = "0123456789abcdef";
pub const KEY: &str = "kaaaaaaaa";
pub const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
pub const S5: Duration = Duration::from_secs(5);
/// The default time of a hook call, in Unix seconds.
pub const NOW: u64 = 1_000_000;
/// The delivery line of two unread messages.
pub const L2: &str = "zygo: 2 new messages; read them with mail_read";

pub fn paths(t: &Path) -> Paths {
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

/// The clock at `.0` Unix seconds.
pub struct Fixed(pub u64);

impl Clock for Fixed {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.0)
    }
}

pub type Calls = Rc<RefCell<Vec<Vec<String>>>>;

/// A spawner that records each argument list and, for each start, the content of the file `last_start` at that time;
/// `fail` gives an error for each start.
pub struct Rec {
    pub calls: Calls,
    pub seen: Rc<RefCell<Vec<Option<u64>>>>,
    pub last_start: PathBuf,
    pub fail: bool,
}

impl Spawner for Rec {
    fn start(&self, args: &[&str]) -> Result<(), String> {
        self.calls.borrow_mut().push(args.iter().map(|a| a.to_string()).collect());
        let at = std::fs::read_to_string(&self.last_start).ok().and_then(|t| t.trim().parse().ok());
        self.seen.borrow_mut().push(at);
        if self.fail {
            Err("refused".into())
        } else {
            Ok(())
        }
    }
}

#[derive(Default)]
struct Book {
    woken: Vec<(String, u8)>,
    answer: Option<Outcome>,
    scheduled: Vec<PathBuf>,
}

/// The recording turn-end wake: it records each `wake` (the member key and the try) and each `schedule` (the session
/// folder), and answers each `wake` with `Woken` unless a test sets another outcome.
#[derive(Clone, Default)]
pub struct Wakes(Rc<RefCell<Book>>);

impl TurnWake for Wakes {
    fn wake(&self, _: &Paths, _: &Workspace, key: &str, _: &MailConfig, _: SystemTime, try_no: u8) -> Outcome {
        let mut b = self.0.borrow_mut();
        b.woken.push((key.to_string(), try_no));
        b.answer.clone().unwrap_or(Outcome::Woken)
    }

    fn schedule(&self, _: &Workspace, session_dir: &Path) -> anyhow::Result<()> {
        self.0.borrow_mut().scheduled.push(session_dir.to_path_buf());
        Ok(())
    }
}

impl Wakes {
    /// The wakes since the last call.
    pub fn taken(&self) -> Vec<(String, u8)> {
        std::mem::take(&mut self.0.borrow_mut().woken)
    }
    /// The session folders of the scheduled wakes since the last call.
    pub fn scheduled(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.0.borrow_mut().scheduled)
    }
    pub fn answer(&self, o: Outcome) {
        self.0.borrow_mut().answer = Some(o);
    }
}

/// The user config that a test of the hook gives; the default has no `[mail.workspace.*]` table.
pub fn config() -> Result<Config, String> {
    Ok(Config::default())
}

pub fn config_of(text: &str) -> Config {
    toml::from_str(text).unwrap()
}

pub struct Fx {
    pub t: TempDir,
    pub paths: Paths,
    pub dir: PathBuf,
    pub calls: Calls,
    pub seen: Rc<RefCell<Vec<Option<u64>>>>,
    pub wakes: Wakes,
    /// The time of the next hook call, in Unix seconds.
    pub now: Cell<u64>,
    pub config: RefCell<Config>,
}

/// A member session of `agent` with mail `mail` and, in its view, the extra top-level field `newer`.
pub fn fx(agent: &str, mail: bool) -> Fx {
    let t = TempDir::new().unwrap();
    let paths = paths(t.path());
    let dir = paths.sessions_dir.join(SID);
    std::fs::create_dir_all(&dir).unwrap();
    let view = json!({
        "session": SID, "agent": agent, "main_role": "lead", "legend": [], "disabled_roles": [], "work_units": false,
        "results": false, "navigation": false, "mail": mail, "newer": 1,
        "workspace": {"member": {"ws_id": ID, "pane": KEY}, "resume_note": null}
    });
    std::fs::write(dir.join("view.json"), view.to_string()).unwrap();
    Fx {
        t,
        paths,
        dir,
        calls: Default::default(),
        seen: Default::default(),
        wakes: Wakes::default(),
        now: Cell::new(NOW),
        config: Default::default(),
    }
}

impl Fx {
    pub fn sd(&self) -> SessionDir {
        SessionDir::new(self.dir.clone())
    }
    pub fn last_start(&self) -> PathBuf {
        self.paths.workspaces_dir().join(ID).join("mail/sync/last_start")
    }
}

/// `hook::run` for the member session of `f` at the time `f.now`; `fail`: each spawn of a child fails.
pub fn run(f: &Fx, event: &str, payload: Value, fail: bool) -> anyhow::Result<Option<String>> {
    run_bytes(f, event, payload.to_string().as_bytes(), Some(OsString::from(&f.dir)), fail)
}

/// `hook::run` with raw input bytes and the value of `ZYGO_SESSION_DIR`.
pub fn run_bytes(f: &Fx, event: &str, stdin: &[u8], sd: Option<OsString>, fail: bool) -> anyhow::Result<Option<String>> {
    let env = move |k: &str| if k == "ZYGO_SESSION_DIR" { sd.clone() } else { None };
    let spawner = Rec { calls: f.calls.clone(), seen: f.seen.clone(), last_start: f.last_start(), fail };
    let sync = Env { clock: Box::new(Fixed(f.now.get())), spawner: Box::new(spawner) };
    let cfg = || Ok(f.config.borrow().clone());
    let i = Inputs { paths: &f.paths, env: &env, config: &cfg, sync: &sync, turn_wake: &f.wakes };
    hook::run(event, stdin, &i)
}

pub fn run_ok(f: &Fx, event: &str, payload: Value) -> Option<String> {
    run(f, event, payload, false).unwrap()
}

/// The reply of a call as JSON.
pub fn json_of(out: Option<String>) -> Value {
    serde_json::from_str(&out.expect("no reply")).unwrap()
}

pub fn state_with(f: &Fx, phase: Phase, rec: MemberRecord, mutate: impl Fn(&mut Workspace)) -> Store {
    let store = Store::open(&f.paths, ID);
    let t = f.t.path().to_path_buf();
    store
        .update(S5, &mut |w| {
            w.name = "app".into();
            w.tmux_session = "zygo-app".into();
            w.common_dir = t.join("app/.git");
            w.main_root = t.join("app");
            w.loadout = "solo".into();
            w.phase = phase;
            w.members = BTreeMap::from([(KEY.to_string(), rec.clone())]);
            mutate(w);
            Ok(())
        })
        .unwrap();
    store
}

pub fn state(f: &Fx, phase: Phase, rec: MemberRecord) -> Store {
    state_with(f, phase, rec, |_| {})
}

pub fn set_phase(s: &Store, phase: Phase) {
    s.update(S5, &mut |w| {
        w.phase = phase;
        Ok(())
    })
    .unwrap();
}

pub fn pending(agent: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent.parse::<Agent>().unwrap());
    m.state = MemberState::Resumable;
    m.pending = Some(Pending { zygo_session: SID.into(), agent_session: None, started_at: 7, ..Default::default() });
    m
}

/// A member record of the live session `SID` of `agent`; an OpenCode one with the recorded main session `ses_A`.
pub fn rec_live(agent: &str) -> MemberRecord {
    let mut m = MemberRecord::new(agent.parse::<Agent>().unwrap());
    m.state = MemberState::Running;
    m.zygo_session = Some(SID.into());
    if agent == "opencode" {
        m.agent_session = Some("ses_A".into());
    }
    m
}

pub fn direct_rec(agent: &str) -> MemberRecord {
    MemberRecord { direct: true, ..rec_live(agent) }
}

/// Makes the session folder of `f` a live launcher's (a `token` and a held `pid` lock), as long as the file lives.
pub fn live(f: &Fx) -> std::fs::File {
    use std::os::fd::AsRawFd;
    std::fs::write(f.sd().token(), "t").unwrap();
    let pid = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(f.dir.join("pid")).unwrap();
    // SAFETY: `flock` on a descriptor that `pid` owns.
    assert_eq!(unsafe { libc::flock(pid.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) }, 0);
    pid
}

pub fn act(f: &Fx) -> Activity {
    activity::read(&f.sd()).unwrap()
}

/// The busy flag and the tool count of the member.
pub fn bt(f: &Fx) -> (bool, u32) {
    let a = act(f);
    (a.busy, a.tools_running)
}

pub fn set_act(f: &Fx, busy: bool, tools: u32) {
    activity::update(&f.sd(), S5, &mut |a| {
        a.busy = busy;
        a.tools_running = tools;
    })
    .unwrap();
}

/// Writes `n` message files with body `{}` into `new/` of the member `KEY` and returns that folder.
pub fn put_new(f: &Fx, n: usize) -> PathBuf {
    let new = zygo_workspace::mail::mail_dir(&f.paths, ID).join(KEY).join("new");
    std::fs::create_dir_all(&new).unwrap();
    for i in 0..n {
        std::fs::write(new.join(format!("01J{i:023}.json")), "{}").unwrap();
    }
    new
}

pub fn new_ids(f: &Fx) -> Vec<String> {
    zygo_workspace::mail::store::unread_ids(&zygo_workspace::mail::mail_dir(&f.paths, ID), KEY).unwrap()
}

/// The announced ids of `mail-seen.json`; `None` when the file is missing.
pub fn mail_seen(f: &Fx) -> Option<Vec<String>> {
    std::fs::read(f.dir.join("mail-seen.json")).ok().map(|b| serde_json::from_slice(&b).unwrap())
}

/// The text of `errors.log` of the workspace.
pub fn errors(f: &Fx) -> String {
    std::fs::read_to_string(f.paths.workspaces_dir().join(ID).join("errors.log")).unwrap_or_default()
}

/// The lines of `errors.log`, each without its `<secs> ` head.
pub fn error_lines(f: &Fx) -> Vec<String> {
    errors(f).lines().map(|l| l.split_once(' ').map_or(l, |(_, rest)| rest).to_string()).collect()
}

/// The lines of `session.log`.
pub fn slog(f: &Fx) -> Vec<String> {
    std::fs::read_to_string(f.dir.join("session.log")).unwrap_or_default().lines().map(str::to_string).collect()
}
