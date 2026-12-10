//! The host functions of the imports of PH§6.4 and PH§6.6, and WASI preview 2 with the file roots as the only
//! preopened folders. `log` and `clock` need nothing; the other imports need the plugin's grant (its environment,
//! rights and roots, [`HostEnv`]). With no environment set on the host they answer as empty or not available, and
//! WASI has no folder.

mod env;
mod ext;
mod members;
mod own;
mod process;
mod roots;
mod work;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wasmtime::component::{ComponentType, Lift, Linker, Lower, Resource, ResourceTable, ResourceType};
use wasmtime::{ResourceLimiter, StoreContextMut};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

pub(crate) use env::Grant;
pub use env::{
    Clock, ConfigScope, CoreConfig, ExecCall, ExecFn, GitBuilder, HostEnv, ProxyStatus, RepositoryLoadout, SessionFacts, TeamLimit, TeamRead,
    TextSecret, UserSets,
};
pub use env::{IdleAnswer, IdleProbe};
pub use ext::{MemberFacts, SecretOutcome};
pub use members::ProcFacts;

use crate::faults::LogSink;

/// The interfaces of `zygo:host@1.0.0` that a plugin may import.
pub(crate) const IMPORTS_1_0: &[&str] = &["log", "config", "state", "results", "session", "clock", "process", "exec", "git"];

/// The interfaces that `zygo:host@1.1.0` adds (D41; `session-files`, D64).
pub(crate) const IMPORTS_1_1: &[&str] =
    &["invocation", "member", "core-config", "lock", "secrets", "probe", "spawn", "git-ext", "sessions", "approvals", "work-units", "session-files"];

/// The versions under which the host serves the interfaces of 1.0.0 (D41).
const VERSIONS: &[&str] = &["1.0.0", "1.1.0", "1.2.0", "1.3.0"];

/// The data of the store of one plugin instance.
pub(crate) struct PluginState {
    /// `<marketplace>:<name>`.
    pub label: String,
    pub log: Arc<dyn LogSink>,
    pub start: Instant,
    pub limits: Limits,
    /// What the plugin may reach; `None` when the host has no environment.
    pub grant: Option<Grant>,
    /// The end of the current call, its start plus its limit: a host call that waits or runs a program waits at most
    /// until it ([`PluginState::left`]); `None` is no limit (CLI mode, D43).
    pub end: Option<Instant>,
    /// True while a verb call in CLI mode runs (D42).
    pub cli: bool,
    /// The arguments of the current verb call: the paths `invocation.read-arg-file` may read.
    pub args: Vec<String>,
    /// The `lock.held` handles of the current call, by handle number; the host drops them at the end of the call.
    pub locks: HashMap<u32, ext::Held>,
    pub next_lock: u32,
    /// The WASI context: the preopened roots, no network, no environment, no arguments, no stdio.
    pub wasi: WasiCtx,
    pub table: ResourceTable,
}

impl PluginState {
    /// The store data of a new instance. An error names a root that could not be opened.
    pub fn new(label: String, log: Arc<dyn LogSink>, memory: usize, grant: Option<Grant>, limit: Option<Duration>) -> Result<PluginState, String> {
        let cli = grant.as_ref().is_some_and(|g| g.env.cli);
        let wasi = roots::wasi_ctx(grant.as_ref(), cli)?;
        Ok(PluginState {
            label,
            log,
            start: Instant::now(),
            limits: Limits { memory, hit: false },
            grant,
            end: limit.and_then(|l| Instant::now().checked_add(l)),
            cli: false,
            args: Vec::new(),
            locks: HashMap::new(),
            next_lock: 1,
            wasi,
            table: ResourceTable::new(),
        })
    }

    /// The time left to the end of the call: `Ok(None)` with no limit (CLI mode, D43). A host call that starts with
    /// no time left fails at once.
    pub fn left(&self) -> Result<Option<Duration>, String> {
        match self.end {
            None => Ok(None),
            Some(end) => match end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
                Some(d) => Ok(Some(d)),
                None => Err("past the time limit of the call; no time left".to_string()),
            },
        }
    }

    /// The end of a call: every lock handle is dropped (D47) and CLI mode ends.
    pub fn end_call(&mut self) {
        self.locks.clear();
        self.cli = false;
        self.args.clear();
    }
}

impl WasiView for PluginState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}

/// The memory limit of one instance (D13). `hit` records that the limit stopped a growth, so a fault is `Memory`.
pub(crate) struct Limits {
    pub memory: usize,
    pub hit: bool,
}

/// The most table elements an instance may have.
const TABLE_LIMIT: usize = 100_000;

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, _current: usize, desired: usize, _maximum: Option<usize>) -> wasmtime::Result<bool> {
        if desired > self.memory {
            self.hit = true;
            wasmtime::bail!("plugin memory past the limit of {} bytes", self.memory);
        }
        Ok(true)
    }

    fn table_growing(&mut self, _current: usize, desired: usize, _maximum: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= TABLE_LIMIT)
    }
}

/// `process.output`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ProcessOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn name(interface: &str, version: &str) -> String {
    format!("zygo:host/{interface}@{version}")
}

type Cx<'a> = StoreContextMut<'a, PluginState>;

/// Define every import of `zygo:host`, and WASI preview 2, in the linker. The WASI sockets are linked but deny
/// every use, and a component that imports them is refused at load ([`is_allowed_import`]).
pub(crate) fn define(linker: &mut Linker<PluginState>) -> wasmtime::Result<()> {
    wasmtime_wasi::p2::add_to_linker_sync(linker)?;
    for v in VERSIONS {
        define_1_0(linker, v)?;
    }
    define_1_1(linker, "1.1.0")?;
    define_1_1(linker, "1.2.0")?;
    define_1_1(linker, "1.3.0")
}

/// The imports of 1.0.0 under the version name `v`.
fn define_1_0(linker: &mut Linker<PluginState>, v: &str) -> wasmtime::Result<()> {
    let mut log = linker.instance(&name("log", v))?;
    log.func_wrap("write", |cx: Cx<'_>, (line,): (String,)| {
        let s = cx.data();
        s.log.line(&format!("plugin {} log: {line}", s.label));
        Ok(())
    })?;

    let mut config = linker.instance(&name("config", v))?;
    config.func_wrap("table", |cx: Cx<'_>, (): ()| Ok((cx.data().grant.as_ref().map(Grant::config_text).unwrap_or_default(),)))?;

    let mut state = linker.instance(&name("state", v))?;
    state.func_wrap("get", |cx: Cx<'_>, (key,): (String,)| {
        let got = granted(&cx).and_then(|g| roots::read(g, &roots::state_path(&key)?));
        Ok((got.ok(),))
    })?;
    state.func_wrap("set", |cx: Cx<'_>, (key, value): (String, Vec<u8>)| {
        Ok((granted(&cx).and_then(|g| roots::write(g, &roots::state_path(&key)?, &value)),))
    })?;
    state.func_wrap("remove", |cx: Cx<'_>, (key,): (String,)| Ok((granted(&cx).and_then(|g| roots::remove(g, &roots::state_path(&key)?)),)))?;

    let mut results = linker.instance(&name("results", v))?;
    results.func_wrap("save", |cx: Cx<'_>, (command, output): (String, String)| {
        let saved = granted(&cx).and_then(|g| {
            zygo_results::Store::put(&g.env.results_dir, &command, Some(&g.env.session.id), output.as_bytes())
                .map(|s| s.id)
                .map_err(|e| format!("results: {e:#}"))
        });
        Ok((saved,))
    })?;
    results.func_wrap("read", |cx: Cx<'_>, (id,): (String,)| {
        let got = granted(&cx).ok().and_then(|g| zygo_results::Store::get(&g.env.results_dir, &id).ok()).map(|s| s.text());
        Ok((got,))
    })?;

    let mut session = linker.instance(&name("session", v))?;
    session.func_wrap("get", |cx: Cx<'_>, (): ()| Ok((cx.data().grant.as_ref().map(|g| g.env.session.clone()).unwrap_or_default(),)))?;

    let mut clock = linker.instance(&name("clock", v))?;
    clock.func_wrap("wall-ms", |cx: Cx<'_>, (): ()| {
        let now = cx.data().grant.as_ref().map_or_else(SystemTime::now, |g| (g.env.clock)());
        let ms = now.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        Ok((ms,))
    })?;
    clock.func_wrap("monotonic-ns", |cx: Cx<'_>, (): ()| Ok((cx.data().start.elapsed().as_nanos() as u64,)))?;

    linker.instance(&name("process", v))?;

    let mut exec = linker.instance(&name("exec", v))?;
    exec.func_wrap("run", |cx: Cx<'_>, (program, args, stdin): (String, Vec<String>, Vec<u8>)| {
        Ok((left_and_granted(&cx).and_then(|(g, deadline)| process::exec(g, &program, &args, stdin, deadline)),))
    })?;

    let mut git = linker.instance(&name("git", v))?;
    git.func_wrap("run", |cx: Cx<'_>, (dir, args): (String, Vec<String>)| {
        Ok((left_and_granted(&cx).and_then(|(g, deadline)| process::git(g, &dir, &args, deadline)),))
    })?;
    Ok(())
}

/// The imports that 1.1.0 adds (D41 to D48), under the version name `v`; `probe.link-count` from `1.2.0` and `probe.idle` from `1.3.0`.
fn define_1_1(linker: &mut Linker<PluginState>, v: &str) -> wasmtime::Result<()> {
    let mut inv = linker.instance(&name("invocation", v))?;
    inv.func_wrap("cwd", |_: Cx<'_>, (): ()| Ok((ext::cwd(),)))?;
    inv.func_wrap("cli", |cx: Cx<'_>, (): ()| Ok((cx.data().cli,)))?;
    inv.func_wrap("read-arg-file", |cx: Cx<'_>, (path, max): (String, u64)| {
        let s = cx.data();
        if !s.cli {
            return Ok((Err("read-arg-file needs CLI mode".to_string()),));
        }
        Ok((ext::read_arg_file(&s.args, &path, max),))
    })?;
    inv.func_wrap("trap-signals", |cx: Cx<'_>, (on,): (bool,)| {
        if cx.data().cli {
            ext::trap_signals(on);
        }
        Ok(())
    })?;
    inv.func_wrap("root-path", |cx: Cx<'_>, (root,): (String,)| Ok((granted(&cx).ok().and_then(|g| ext::root_path(g, &root)),)))?;
    inv.func_wrap("take-signal", |cx: Cx<'_>, (): ()| Ok((if cx.data().cli { ext::take_signal() } else { None },)))?;

    let mut member = linker.instance(&name("member", v))?;
    member.func_wrap("get", |cx: Cx<'_>, (): ()| Ok((granted(&cx).ok().and_then(ext::member),)))?;

    let mut config = linker.instance(&name("core-config", v))?;
    config.func_wrap("section", |cx: Cx<'_>, (section, scope): (String, ConfigScope)| {
        Ok((granted(&cx).and_then(|g| ext::section(g, &section, scope)),))
    })?;
    config.func_wrap("workspace-files", |cx: Cx<'_>, (): ()| Ok((granted(&cx).ok().and_then(ext::workspace_files),)))?;
    config.func_wrap("user-sets", |cx: Cx<'_>, (key,): (String,)| Ok((granted(&cx).and_then(|g| ext::user_sets(g, &key)),)))?;
    config.func_wrap("team-max-members", |cx: Cx<'_>, (): ()| Ok((granted(&cx).and_then(ext::team_max_members),)))?;

    let mut lock = linker.instance(&name("lock", v))?;
    lock.resource("held", ResourceType::host::<ext::Held>(), |mut cx, rep| {
        cx.data_mut().locks.remove(&rep);
        Ok(())
    })?;
    lock.func_wrap("acquire", |mut cx: Cx<'_>, (path, mode, wait): (String, ext::LockMode, u32)| {
        let got = left_and_granted(&cx).and_then(|(g, left)| ext::acquire(g, &path, mode, wait_for(wait.into(), left)));
        Ok((keep_lock(cx.data_mut(), got),))
    })?;

    let mut secrets = linker.instance(&name("secrets", v))?;
    secrets.func_wrap("check", |cx: Cx<'_>, (json, root): (String, String)| {
        let r = match granted(&cx) {
            Ok(g) => ext::secrets(g, &json, &root),
            Err(e) => ext::SecretOutcome::CouldNotRun(e),
        };
        Ok((r,))
    })?;
    secrets.func_wrap("text-check", |cx: Cx<'_>, (text,): (String,)| {
        let r = match granted(&cx) {
            Ok(g) => ext::text_secret(g, &text),
            Err(e) => ext::SecretOutcome::CouldNotRun(e),
        };
        Ok((r,))
    })?;

    let mut probe = linker.instance(&name("probe", v))?;
    probe.func_wrap("stat", |cx: Cx<'_>, (path, follow): (String, bool)| {
        Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| ext::stat(&path, follow)),))
    })?;
    if v == "1.3.0" {
        probe.func_wrap("idle", |cx: Cx<'_>, (session, timeout_ms): (String, u32)| {
            let answer = left_and_granted(&cx).and_then(|(g, left)| {
                ext::probe_right(g)?;
                ext::idle(g, &session, wait_for(timeout_ms.into(), left))
            });
            Ok((answer,))
        })?;
    }
    if v == "1.2.0" || v == "1.3.0" {
        probe.func_wrap("link-count", |cx: Cx<'_>, (path, follow): (String, bool)| {
            Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| ext::link_count(&path, follow)),))
        })?;
    }
    probe.func_wrap("uid", |cx: Cx<'_>, (): ()| Ok((granted(&cx).and_then(ext::probe_right).map_or(0, |()| ext::uid()),)))?;
    probe.func_wrap("private-socket", |cx: Cx<'_>, (path, create): (String, bool)| {
        Ok((granted(&cx).and_then(ext::probe_right).and_then(|()| ext::private_socket(&path, create)),))
    })?;
    probe.func_wrap("process", |cx: Cx<'_>, (pid,): (String,)| {
        Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| members::process(&pid)),))
    })?;
    probe.func_wrap("realpath", |cx: Cx<'_>, (path,): (String,)| {
        Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| members::realpath(&path)),))
    })?;
    probe.func_wrap("read-link", |cx: Cx<'_>, (path,): (String,)| {
        Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| members::read_link(&path)),))
    })?;
    probe.func_wrap("home", |cx: Cx<'_>, (): ()| Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| members::home()),)))?;
    probe.func_wrap("cgroup", |cx: Cx<'_>, (proc_dir, pid): (String, String)| {
        Ok((granted(&cx).and_then(ext::probe_right).ok().and_then(|()| members::cgroup(&proc_dir, &pid)),))
    })?;
    probe.func_wrap("list-dir", |cx: Cx<'_>, (path,): (String,)| {
        Ok((granted(&cx).and_then(ext::probe_right).and_then(|()| members::list_dir(&path)),))
    })?;

    let mut sessions = linker.instance(&name("sessions", v))?;
    sessions.func_wrap("live", |cx: Cx<'_>, (id,): (String,)| Ok((granted(&cx).is_ok_and(|g| members::live(g, &id)),)))?;
    sessions.func_wrap("read", |cx: Cx<'_>, (id, file, max): (String, String, u64)| {
        Ok((granted(&cx).and_then(|g| members::read(g, &id, &file, max)),))
    })?;
    sessions.func_wrap("list-work", |cx: Cx<'_>, (id,): (String,)| Ok((granted(&cx).and_then(|g| members::list_work(g, &id)),)))?;
    sessions.func_wrap("proxy-status", |cx: Cx<'_>, (id, timeout_ms): (String, u64)| {
        Ok((left_and_granted(&cx).and_then(|(g, left)| members::proxy_status(g, &id, wait_for(timeout_ms, left))),))
    })?;
    sessions.func_wrap("terminate", |cx: Cx<'_>, (id,): (String,)| Ok((granted(&cx).and_then(|g| members::terminate(g, &id)),)))?;

    let mut approvals = linker.instance(&name("approvals", v))?;
    approvals.func_wrap("approved", |cx: Cx<'_>, (ws_id, digest): (String, String)| {
        Ok((granted(&cx).is_ok_and(|g| members::approved(g, &ws_id, &digest)),))
    })?;
    approvals.func_wrap("approve", |cx: Cx<'_>, (ws_id, digest): (String, String)| {
        Ok((granted(&cx).and_then(|g| members::approve(g, &ws_id, &digest)),))
    })?;

    let mut work = linker.instance(&name("work-units", v))?;
    work.func_wrap("write", |cx: Cx<'_>, (row,): (String,)| Ok((granted(&cx).and_then(|g| work::write(g, &row)),)))?;
    work.func_wrap("set-verdict", |cx: Cx<'_>, (unit, round, verdict): (String, u32, String)| {
        Ok((granted(&cx).and_then(|g| work::set_verdict(g, &unit, round, &verdict)),))
    })?;
    work.func_wrap("facts", |cx: Cx<'_>, (): ()| Ok((granted(&cx).ok().and_then(work::facts),)))?;
    work.func_wrap("read-tail", |cx: Cx<'_>, (path, max): (String, u64)| Ok((granted(&cx).ok().and_then(|g| work::read_tail(g, &path, max)),)))?;
    work.func_wrap("read-file", |cx: Cx<'_>, (path, max): (String, u64)| {
        Ok((granted(&cx).map_err(|_| work::ReadError::Unreadable).and_then(|g| work::read_file(g, &path, max)),))
    })?;

    let mut files = linker.instance(&name("session-files", v))?;
    files.func_wrap("read-at", |cx: Cx<'_>, (file, offset, max): (String, u64, u64)| {
        Ok((granted(&cx).and_then(|g| own::read_at(g, &file, offset, max)),))
    })?;
    files.func_wrap("read-tail", |cx: Cx<'_>, (file, max): (String, u64)| Ok((granted(&cx).and_then(|g| own::read_tail(g, &file, max)),)))?;
    files.func_wrap("write", |cx: Cx<'_>, (file, data): (String, Vec<u8>)| Ok((granted(&cx).and_then(|g| own::write(g, &file, &data)),)))?;
    files.func_wrap("append", |cx: Cx<'_>, (file, data): (String, Vec<u8>)| Ok((granted(&cx).and_then(|g| own::append(g, &file, &data)),)))?;
    files.func_wrap("remove", |cx: Cx<'_>, (file,): (String,)| Ok((granted(&cx).and_then(|g| own::remove(g, &file)),)))?;
    files.func_wrap("lock", |mut cx: Cx<'_>, (file, mode, wait): (String, ext::LockMode, u32)| {
        let got = left_and_granted(&cx).and_then(|(g, left)| own::lock(g, &file, mode, wait_for(wait.into(), left)));
        Ok((keep_lock(cx.data_mut(), got),))
    })?;

    let mut spawn = linker.instance(&name("spawn", v))?;
    spawn.func_wrap("run", |cx: Cx<'_>, (program, args, stdin, opts): (String, Vec<String>, Vec<u8>, process::RunOpts)| {
        let cli = cx.data().cli;
        Ok((left_and_granted(&cx).and_then(|(g, deadline)| process::spawn_run(g, &program, &args, stdin, &opts, deadline, cli)),))
    })?;
    spawn.func_wrap("run-until", |cx: Cx<'_>, (program, args, stdin, opts, timeout_ms): (String, Vec<String>, Vec<u8>, process::RunOpts, u64)| {
        Ok((left_and_granted(&cx).and_then(|(g, deadline)| process::spawn_run_until(g, &program, &args, stdin, &opts, deadline, timeout_ms)),))
    })?;
    spawn.func_wrap("start", |cx: Cx<'_>, (program, args, opts): (String, Vec<String>, process::Detached)| {
        Ok((left_and_granted(&cx).and_then(|(g, _)| process::spawn_start(g, &program, &args, &opts)),))
    })?;
    spawn.func_wrap("which", |cx: Cx<'_>, (program,): (String,)| Ok((granted(&cx).ok().and_then(|g| process::which(g, &program)),)))?;
    spawn.func_wrap("zygo-path", |_: Cx<'_>, (): ()| Ok((process::zygo_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),)))?;

    let mut git = linker.instance(&name("git-ext", v))?;
    git.func_wrap(
        "run",
        |cx: Cx<'_>, (builder, dir, args, set_env, stdin): (process::GitKind, Option<String>, Vec<String>, Vec<(String, String)>, Vec<u8>)| {
            Ok((left_and_granted(&cx).and_then(|(g, deadline)| process::git_ext(g, builder, dir.as_deref(), &args, &set_env, stdin, deadline)),))
        },
    )?;
    git.func_wrap(
        "run-until",
        |cx: Cx<'_>,
         (builder, dir, args, set_env, stdin, timeout_ms): (process::GitKind, Option<String>, Vec<String>, Vec<(String, String)>, Vec<u8>, u64)| {
            Ok((left_and_granted(&cx)
                .and_then(|(g, left)| process::git_ext(g, builder, dir.as_deref(), &args, &set_env, stdin, process::until(left, timeout_ms))),))
        },
    )?;
    Ok(())
}

/// A lock that `lock.acquire` or `session-files.lock` took, kept in the call's handles; the host drops it at the end
/// of the call (D47).
fn keep_lock(s: &mut PluginState, got: Result<Option<ext::Held>, String>) -> Result<Option<Resource<ext::Held>>, String> {
    got.map(|held| {
        held.map(|h| {
            let rep = s.next_lock;
            s.next_lock = s.next_lock.wrapping_add(1).max(1);
            s.locks.insert(rep, h);
            Resource::<ext::Held>::new_own(rep)
        })
    })
}

/// The grant and the time left of the call ([`PluginState::left`]): a host call that waits or runs a program starts
/// with it, and fails at once when the call has no time left.
fn left_and_granted<'a>(cx: &'a Cx<'_>) -> Result<(&'a Grant, Option<Duration>), String> {
    let g = granted(cx)?;
    Ok((g, cx.data().left()?))
}

/// The wait of a host call: the plugin's own `wait_ms` at most, and the time left of the call at most.
fn wait_for(wait_ms: u64, left: Option<Duration>) -> Duration {
    let own = Duration::from_millis(wait_ms);
    left.map_or(own, |l| l.min(own))
}

/// The grant of the plugin of a call, or the error of a host with no environment.
fn granted<'a>(cx: &'a Cx<'_>) -> Result<&'a Grant, String> {
    cx.data().grant.as_ref().ok_or_else(|| "the plugin environment is not set".to_string())
}

/// Whether an import name is an interface of `zygo:host` at a supported major:
/// `zygo:host/<interface>@<major>.<minor>.<patch>`.
pub(crate) fn is_host_import(import: &str) -> bool {
    let Some(rest) = import.strip_prefix("zygo:host/") else { return false };
    let Some((interface, version)) = rest.split_once('@') else { return false };
    let known = IMPORTS_1_0.contains(&interface) || (IMPORTS_1_1.contains(&interface) && version != "1.0.0");
    known && crate::host::supported_major(version)
}

/// The WASI packages that give a network: a component that imports them is refused (PH§6.2).
pub(crate) const NETWORK: &[&str] = &["wasi:sockets/", "wasi:http/"];

/// Whether an import name is a WASI interface other than the network.
pub(crate) fn is_wasi_import(import: &str) -> bool {
    import.starts_with("wasi:") && !NETWORK.iter().any(|n| import.starts_with(n))
}

/// Whether a plugin may import an interface: `zygo:host` at a supported major, or WASI other than the network.
pub(crate) fn is_allowed_import(import: &str) -> bool {
    is_host_import(import) || is_wasi_import(import)
}

/// Why an import that [`is_allowed_import`] refuses is refused.
pub(crate) fn refusal(import: &str) -> &'static str {
    if NETWORK.iter().any(|n| import.starts_with(n)) {
        "a WASI network interface: plugins get no network"
    } else {
        "outside zygo:host"
    }
}
