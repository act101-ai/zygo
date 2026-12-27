//! The plugin `zygo-mail` (plugin host design PH§6.1, PH-21): the module `mail` out of the binary. It gives the MCP
//! tools `mail_send`, `mail_read` and `mail_list` (M§8, M§8a item 2, M§9), the verb `mail` (the local forms of
//! `zygo mail ls|read|send` and `/zygo:mail`, M§8) and the line 1 segments `name` and `mail` (M§9a).
//!
//! The mail is today's maildir store (M§5): `<workspace root>/<id>/mail/<pane key>/{tmp,new,cur}/<ULID>.json`, with
//! `mail/lock` taken shared by a delivery and a read (M§5 P1) through `lock.acquire`, the lock of the core. The
//! wake after a send or an import (M§7.3) is [`wake`]: the idle check is the host call `probe.idle`. Mail sync (PH-22, [`sync`]) is here too: the send to
//! `<name>@<host>`, the `remote` field of `mail_list`, the sync line of `ls`, `zygo mail watch` and `zygo mail sync`.
//! Its side-branch worktree is in the root `workspace-cache`, the workspace cache folder.
//!
//! The logic is plain Rust over [`Host`], [`sync::sys::Sys`] and root folders, so its tests run on the build machine;
//! only a `wasm32` build has the component (`component`).

pub mod command;
pub mod mail;
pub mod segments;
pub mod store;
pub mod sync;
pub mod text;
pub mod tools;
pub mod verb;
pub mod wake;

/// The facts of the member of the session (`member.get`, D47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub workspace: String,
    pub pane: String,
    pub direct: bool,
    pub mail: bool,
}

/// A held lock; released on drop.
pub type Held = Box<dyn std::any::Any>;

/// The host calls of the plugin.
pub trait Host {
    /// The wall clock, in ms since the Unix epoch (`clock.wall-ms`).
    fn now_ms(&self) -> u64;
    /// 80 random bits of a ULID (WASI random).
    fn random80(&self) -> u128;
    /// `lock.acquire(path, mode, wait-ms)` on a root path: `Ok(None)` when another holder kept it for the whole wait.
    fn lock(&self, path: &str, exclusive: bool, wait_ms: u32) -> Result<Option<Held>, String>;
    /// `[mail] max_unread` of the user config (`core-config`), 500 when it is not set or does not load.
    fn max_unread(&self) -> u32;
    /// The wake of `keys` after a send (M§7.3).
    fn wake(&self, ws_id: &str, keys: &[String]);
    /// The own-pane wake of a hook (the entry `wake-own`): [`wake::wake_own`] with the host calls of the plugin and the
    /// call budget [`wake::own_budget_ms`] of `budget_ms`, the time that the hook has left (`--budget-ms`).
    fn wake_own(&self, p: &store::Paths<'_>, ws: &store::Workspace, key: &str, own: wake::Own, budget_ms: Option<u32>) -> wake::Outcome;
    /// `member.get`.
    fn member(&self) -> Option<Member>;
    /// Run a bounded core mail command.
    fn peer_command(&self, _args: &[String], _bound_ms: u64) -> Result<String, String> {
        Err("zygo: peer mail is unavailable".into())
    }
    /// The trusted launch identifier; absent only for test hosts.
    fn launch_session(&self) -> Option<String> {
        None
    }
}

/// The default of `[mail] max_unread` (`zygo_config::MailConfig`).
pub const MAX_UNREAD_DEFAULT: u32 = 500;

/// `max_unread` of the TOML text of the section `[mail]`: the value of the line `max_unread = <n>`; else the default.
pub fn max_unread_of(section: Option<&str>) -> u32 {
    section
        .and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("max_unread")?.trim_start().strip_prefix('=')?.trim().parse::<u32>().ok()))
        .unwrap_or(MAX_UNREAD_DEFAULT)
}

/// The component: the bindings of `zygo:host@1.1.0` and the exports `tool`, `verb` and `segment`.
#[cfg(target_arch = "wasm32")]
mod component {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit",
        inline: "
            package zygo:mail;

            world mail {
                import zygo:host/log@1.1.0;
                import zygo:host/clock@1.1.0;
                import zygo:host/exec@1.1.0;
                import zygo:host/member@1.1.0;
                import zygo:host/core-config@1.1.0;
                import zygo:host/lock@1.1.0;
                import zygo:host/invocation@1.1.0;
                import zygo:host/git-ext@1.1.0;
                import zygo:host/probe@1.1.0;
                import zygo:host/probe@1.3.0;
                import zygo:host/sessions@1.1.0;
                import zygo:host/secrets@1.1.0;
                import zygo:host/spawn@1.1.0;
                export zygo:host/tool@1.1.0;
                export zygo:host/verb@1.1.0;
                export zygo:host/segment@1.1.0;
            }
        ",
        world: "zygo:mail/mail",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
        generate_all,
    });

    use std::path::{Component, Path, PathBuf};
    use std::rc::Rc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use exports::zygo::host1_1_0::segment::{Guest as SegmentGuest, SegmentText};
    use exports::zygo::host1_1_0::tool::{Guest as ToolGuest, ToolDef, ToolResult};
    use exports::zygo::host1_1_0::verb::{Guest as VerbGuest, VerbOutput};
    use zygo::host1_1_0::{clock, core_config, exec, git_ext, invocation, lock, member, probe, secrets, sessions, spawn};
    use zygo::host1_3_0::probe as probe_idle;

    use crate::sync::sys::{self, Builder, Output, Secret, Sys};
    use crate::wake::{Idle, WakeSys};
    use crate::{Held, Host, Member};

    /// The host of a component call.
    struct Wasm;

    impl Host for Wasm {
        fn peer_command(&self, args: &[String], bound_ms: u64) -> Result<String, String> {
            let opts = spawn::Options { cwd: None, set_env: Vec::new(), unset_env: Vec::new(), terminal: false };
            // The host resolves the manifest verb to this running executable.
            let output = spawn::run_until("zygo", args, &[], &opts, bound_ms)?;
            if output.status == 0 {
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            } else {
                Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
            }
        }

        fn now_ms(&self) -> u64 {
            clock::wall_ms()
        }

        fn random80(&self) -> u128 {
            // WASI random seeds the keys of `RandomState`; two hashes give 128 bits.
            use std::hash::{BuildHasher, Hasher};
            let mut a = std::collections::hash_map::RandomState::new().build_hasher();
            a.write_u64(clock::monotonic_ns());
            let mut b = std::collections::hash_map::RandomState::new().build_hasher();
            b.write_u64(a.finish());
            ((u128::from(a.finish()) << 64) | u128::from(b.finish())) & ((1u128 << 80) - 1)
        }

        fn lock(&self, path: &str, exclusive: bool, wait_ms: u32) -> Result<Option<Held>, String> {
            let mode = if exclusive { lock::Mode::Exclusive } else { lock::Mode::Shared };
            lock::acquire(path, mode, wait_ms).map(|h| h.map(|h| Box::new(h) as Held))
        }

        fn max_unread(&self) -> u32 {
            // The session scope: the config the tools got at their start in `zygo mcp` (the user scope is the config
            // of each call, which mail sync reads); in a `zygo mail` call both are the user config (`[mail]` is not a
            // repository setting).
            crate::max_unread_of(core_config::section("mail", core_config::Scope::Session).ok().flatten().as_deref())
        }

        fn wake(&self, ws_id: &str, keys: &[String]) {
            wake(ws_id, keys);
        }

        fn wake_own(
            &self,
            p: &crate::store::Paths<'_>,
            ws: &crate::store::Workspace,
            key: &str,
            own: crate::wake::Own,
            budget_ms: Option<u32>,
        ) -> crate::wake::Outcome {
            crate::wake::wake_own(
                &WasmWake { end_ns: Some(clock::monotonic_ns() + u64::from(crate::wake::own_budget_ms(budget_ms)) * 1_000_000) },
                p,
                ws,
                key,
                own,
            )
        }

        fn member(&self) -> Option<Member> {
            member::get().map(|f| Member { workspace: f.workspace, pane: f.pane, direct: f.direct, mail: f.mail })
        }

        fn launch_session(&self) -> Option<String> {
            let id = invocation::root_path("session")
                .and_then(|root| Path::new(&root).parent()?.parent()?.file_name()?.to_str().map(str::to_owned))
                .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()));
            Some(id.unwrap_or_default())
        }
    }

    /// The wake of `keys` (M§7.3), in this plugin: [`crate::wake::after_send`] on the workspace `ws_id`.
    fn wake(ws_id: &str, keys: &[String]) {
        crate::wake::after_send(&WasmWake { end_ns: None }, &crate::store::Paths { root: root(), id: ws_id }, keys);
    }

    /// The host calls of the wake in a component call. `end_ns` is the end of the call budget on the monotonic clock;
    /// none: the sender, which the host limit of the call bounds.
    struct WasmWake {
        end_ns: Option<u64>,
    }

    impl WakeSys for WasmWake {
        fn now_ms(&self) -> u64 {
            clock::wall_ms()
        }

        fn lock(&self, path: &str, wait_ms: u32) -> Result<Option<Held>, String> {
            lock::acquire(path, lock::Mode::Exclusive, wait_ms).map(|h| h.map(|h| Box::new(h) as Held))
        }

        fn left_ms(&self) -> u32 {
            self.end_ns.map_or(u32::MAX, |end| u32::try_from(end.saturating_sub(clock::monotonic_ns()) / 1_000_000).unwrap_or(u32::MAX))
        }

        fn idle(&self, session: &str, bound_ms: u32) -> Result<Idle, String> {
            probe_idle::idle(session, bound_ms).map(|a| match a {
                probe_idle::IdleAnswer::Idle => Idle::Idle,
                probe_idle::IdleAnswer::Quiet(ms) => Idle::Quiet(ms),
                probe_idle::IdleAnswer::Busy => Idle::Busy,
            })
        }

        fn live(&self, session: &str) -> bool {
            sessions::live(session)
        }

        fn tmux(&self, args: &[String]) -> Result<String, String> {
            self.tmux_reserving(args, 0)
        }

        fn tmux_reserving(&self, args: &[String], reserve_ms: u32) -> Result<String, String> {
            // With a budget the call stops at the time left less `reserve_ms`, at least `TMUX_FLOOR_MS`, so no wait runs
            // past the budget and an Enter is never cut off; the host kills the process group at the stop.
            let o = match self.end_ns {
                None => exec::run("tmux", args, &[])?,
                Some(_) => {
                    let opts = spawn::Options { cwd: None, set_env: Vec::new(), unset_env: Vec::new(), terminal: false };
                    spawn::run_until("tmux", args, &[], &opts, u64::from(crate::wake::tmux_bound_ms(self.left_ms(), reserve_ms)))?
                }
            };
            if o.status == 0 {
                return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
            }
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            Err(if err.is_empty() { format!("tmux failed with status {} and printed no error", o.status) } else { err })
        }

        fn zygo(&self) -> String {
            spawn::zygo_path()
        }

        fn sessions_dir(&self) -> Option<PathBuf> {
            // The workspace cache folder and the session folders are siblings under the zygo cache folder.
            let cache = invocation::root_path("workspace-cache")?;
            Path::new(&cache).parent().map(|p| p.join("sessions"))
        }

        fn mail_section(&self) -> Result<Option<String>, String> {
            core_config::section("mail", core_config::Scope::User)
        }
    }

    /// The host calls of mail sync in a component call.
    struct WasmSys;

    impl Sys for WasmSys {
        fn git(&self, builder: Builder, dir: Option<&Path>, args: &[&str], set_env: &[(&str, &str)], timeout: Duration) -> Result<Output, String> {
            let b = match builder {
                Builder::Hardened => git_ext::Builder::Hardened,
                Builder::Repo => git_ext::Builder::Repo,
            };
            let dir = dir.map(|d| d.to_string_lossy().into_owned());
            let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
            let env: Vec<(String, String)> = set_env.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
            let ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX).max(1);
            git_ext::run_until(b, dir.as_deref(), &args, &env, &[], ms).map(|o| Output { status: o.status, stdout: o.stdout, stderr: o.stderr })
        }

        fn now(&self) -> SystemTime {
            UNIX_EPOCH + Duration::from_millis(clock::wall_ms())
        }

        fn lock(&self, path: &Path, exclusive: bool, wait_ms: u32) -> Result<Option<sys::Held>, String> {
            let mode = if exclusive { lock::Mode::Exclusive } else { lock::Mode::Shared };
            lock::acquire(&path.to_string_lossy(), mode, wait_ms).map(|h| h.map(|h| Box::new(h) as sys::Held))
        }

        fn file_id(&self, path: &Path) -> Option<(u64, u64)> {
            probe::stat(&self.host_path(path).to_string_lossy(), false).map(|m| (m.dev, m.ino))
        }

        fn secrets(&self, json: &str, root: &Path) -> Secret {
            match secrets::check(json, &root.to_string_lossy()) {
                secrets::Outcome::Clear => Secret::Clear,
                secrets::Outcome::Finding(ids) => Secret::Finding(ids),
                secrets::Outcome::CouldNotRun(c) => Secret::CouldNotRun(c),
            }
        }

        fn spawn_sync(&self, ws_id: &str) -> Result<(), String> {
            let args: Vec<String> = ["mail", "sync", "--ws-id", ws_id, "--background"].iter().map(|a| (*a).to_string()).collect();
            spawn::start("zygo", &args, &spawn::Detached { log: None, set_env: Vec::new() }).map(|_| ())
        }

        fn wake(&self, ws_id: &str, keys: &[String]) {
            wake(ws_id, keys);
        }

        fn mail_section(&self) -> Result<Option<String>, String> {
            core_config::section("mail", core_config::Scope::User)
        }

        fn realpath(&self, p: &Path) -> Option<PathBuf> {
            probe::realpath(&p.to_string_lossy()).map(PathBuf::from)
        }

        fn host_path(&self, p: &Path) -> PathBuf {
            if p.is_absolute() {
                return p.to_path_buf();
            }
            let mut parts = p.components();
            let Some(Component::Normal(root)) = parts.next() else { return p.to_path_buf() };
            match invocation::root_path(&root.to_string_lossy()) {
                Some(base) => Path::new(&base).join(parts.as_path()),
                None => p.to_path_buf(),
            }
        }
    }

    /// The root `workspace` (PH§6.6): the workspace state folder.
    fn root() -> &'static Path {
        Path::new("workspace")
    }

    /// The root `workspace-cache` (PH-22): the workspace cache folder (the side-branch worktree of mail sync).
    fn cache() -> &'static Path {
        Path::new("workspace-cache")
    }

    /// Installs the host calls of mail sync for this export call.
    fn enter() {
        sys::install(Rc::new(WasmSys));
    }

    struct Mail;

    impl ToolGuest for Mail {
        fn list() -> Vec<ToolDef> {
            enter();
            crate::tools::list(&Wasm)
                .into_iter()
                .map(|d| ToolDef { name: d.name.to_string(), description: d.description, input_schema: d.input_schema.to_string() })
                .collect()
        }

        fn call(name: String, args: String) -> ToolResult {
            enter();
            match crate::tools::call(&Wasm, root(), cache(), &name, &args) {
                Ok(text) => ToolResult { text, is_error: false },
                Err(text) => ToolResult { text, is_error: true },
            }
        }
    }

    /// The facts of the shell that `zygo mail ...` needs (`crate::command::Cli`).
    struct WasmCli;

    impl crate::command::Cli for WasmCli {
        fn env(&self, name: &str) -> Option<String> {
            std::env::var(name).ok()
        }

        fn cwd(&self) -> String {
            invocation::cwd()
        }

        fn read_arg_file(&self, path: &str, max: u64) -> Result<Vec<u8>, String> {
            invocation::read_arg_file(path, max)
        }

        fn now(&self) -> Duration {
            Duration::from_nanos(clock::monotonic_ns())
        }

        fn sleep(&self, d: Duration) {
            std::thread::sleep(d);
        }
    }

    impl VerbGuest for Mail {
        fn run(name: String, args: Vec<String>, _tty: bool) -> VerbOutput {
            enter();
            // CLI mode (D42): stdin and stderr are zygo's own (the question of `--drop-host`); outside it they are
            // empty and discarded.
            let (stdin, stderr) = (std::io::stdin(), std::io::stderr());
            let (mut input, mut ask) = (stdin.lock(), stderr.lock());
            let mut term = crate::verb::Term { input: &mut input, ask: &mut ask };
            // A call from a shell (`zygo mail ...`, CLI mode) is the command line; any other call is the protocol of
            // `crate::verb` (the hooks, `/zygo:mail`).
            let o = if invocation::cli() && name == "mail" {
                crate::command::run(&Wasm, &WasmCli, root(), cache(), &args, &mut term)
            } else {
                crate::verb::run(&Wasm, root(), cache(), &name, &args, &mut term)
            };
            VerbOutput { stdout: o.stdout, stderr: o.stderr, code: o.code }
        }
    }

    impl SegmentGuest for Mail {
        fn render(name: String, status: String, _width: u32) -> Option<SegmentText> {
            crate::segments::render(&name, &status).map(|text| SegmentText { text, drop: 0 })
        }
    }

    export!(Mail);
}
