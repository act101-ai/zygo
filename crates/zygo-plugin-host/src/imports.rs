//! The host functions of the imports of PH§6.4. `log` and `clock` are whole here. `config`, `state`, `results`,
//! `session`, `exec` and `git` answer as empty or not available until PH-3 gives them the plugin's environment and
//! rights.

use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use wasmtime::component::{ComponentType, Lift, Linker, Lower};
use wasmtime::{ResourceLimiter, StoreContextMut};

use crate::faults::LogSink;

/// The interfaces of `zygo:host` that a plugin may import.
pub(crate) const IMPORTS: &[&str] = &["log", "config", "state", "results", "session", "clock", "process", "exec", "git"];

/// The data of the store of one plugin instance.
pub(crate) struct PluginState {
    /// `<marketplace>:<name>`.
    pub label: String,
    pub log: Arc<dyn LogSink>,
    pub start: Instant,
    pub limits: Limits,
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

/// `session.facts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct Facts {
    pub id: String,
    pub client: String,
    pub toggles: Vec<String>,
    #[component(name = "guard-level")]
    pub guard_level: String,
}

/// `process.output`.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct ProcessOutput {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn name(interface: &str) -> String {
    format!("zygo:host/{interface}@1.0.0")
}

type Cx<'a> = StoreContextMut<'a, PluginState>;

/// Define every import of `zygo:host` in the linker.
pub(crate) fn define(linker: &mut Linker<PluginState>) -> wasmtime::Result<()> {
    let mut log = linker.instance(&name("log"))?;
    log.func_wrap("write", |cx: Cx<'_>, (line,): (String,)| {
        let s = cx.data();
        s.log.line(&format!("plugin {} log: {line}", s.label));
        Ok(())
    })?;

    let mut config = linker.instance(&name("config"))?;
    config.func_wrap("table", |_: Cx<'_>, (): ()| Ok((String::new(),)))?;

    let mut state = linker.instance(&name("state"))?;
    state.func_wrap("get", |_: Cx<'_>, (_key,): (String,)| Ok((None::<Vec<u8>>,)))?;
    state.func_wrap("set", |_: Cx<'_>, (_key, _value): (String, Vec<u8>)| Ok((Err::<(), String>("state is not available".to_string()),)))?;
    state.func_wrap("remove", |_: Cx<'_>, (_key,): (String,)| Ok((Err::<(), String>("state is not available".to_string()),)))?;

    let mut results = linker.instance(&name("results"))?;
    results.func_wrap("save", |_: Cx<'_>, (_command, _output): (String, String)| {
        Ok((Err::<String, String>("the result store is not available".to_string()),))
    })?;
    results.func_wrap("read", |_: Cx<'_>, (_id,): (String,)| Ok((None::<String>,)))?;

    let mut session = linker.instance(&name("session"))?;
    session.func_wrap("get", |_: Cx<'_>, (): ()| Ok((Facts::default(),)))?;

    let mut clock = linker.instance(&name("clock"))?;
    clock.func_wrap("wall-ms", |_: Cx<'_>, (): ()| {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        Ok((ms,))
    })?;
    clock.func_wrap("monotonic-ns", |cx: Cx<'_>, (): ()| Ok((cx.data().start.elapsed().as_nanos() as u64,)))?;

    linker.instance(&name("process"))?;

    let mut exec = linker.instance(&name("exec"))?;
    exec.func_wrap("run", |_: Cx<'_>, (_program, _args, _stdin): (String, Vec<String>, Vec<u8>)| {
        Ok((Err::<ProcessOutput, String>("right exec is not granted".to_string()),))
    })?;

    let mut git = linker.instance(&name("git"))?;
    git.func_wrap("run", |_: Cx<'_>, (_dir, _args): (String, Vec<String>)| {
        Ok((Err::<ProcessOutput, String>("right git is not granted".to_string()),))
    })?;
    Ok(())
}

/// Whether an import name is an interface of `zygo:host` at a supported major:
/// `zygo:host/<interface>@<major>.<minor>.<patch>`.
pub(crate) fn is_host_import(import: &str) -> bool {
    let Some(rest) = import.strip_prefix("zygo:host/") else { return false };
    let Some((interface, version)) = rest.split_once('@') else { return false };
    IMPORTS.contains(&interface) && crate::host::supported_major(version)
}
