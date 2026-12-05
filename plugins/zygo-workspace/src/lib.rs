//! The plugin `zygo-workspace` (plugin host design PH§6.1, PH-23): the module `workspace_tool` out of the binary. It
//! gives the MCP tool `workspace_down` (workspaces design AU65, the fallback of W§17 PW15): it runs `zygo down` for the
//! workspace of the session's member and returns at once; the workspace stops after the turn.
//!
//! The logic is plain Rust over [`Host`] and the root folder `workspace`, so its tests run on the build machine; only
//! a `wasm32` build has the component (`component`).

pub mod sys;
pub mod tool;
pub mod tool_state;
pub mod zc;
pub mod zcore;
pub mod zproxy;
pub mod zwork;

pub mod activity;
pub mod admin;
pub mod args;
pub mod down;
pub mod drain;
pub mod enlist;
pub mod env;
pub mod identity;
pub mod loadout;
pub mod mail;
pub mod mux;
pub mod pool;
pub mod repair;
pub mod snapshot;
pub mod state;
pub mod up;

/// The facts of the member of the session (`member.get`, D47).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub workspace: String,
    pub pane: String,
    pub direct: bool,
}

/// The output of a program (`process.output`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// The status of a program that the kernel reaped itself: the host cannot know it (`spawn.run-until`).
pub const UNKNOWN_STATUS: i32 = i32::MIN;

/// The text of a host error of a program stopped at its limit (`crates/zygo-plugin-host/src/imports/process.rs`).
pub const PAST_LIMIT: &str = "past the time limit";

/// The host calls of the plugin.
pub trait Host {
    /// `member.get`.
    fn member(&self) -> Option<Member>;
    /// The session ID (`session.get`).
    fn session_id(&self) -> String;
    /// The host folder of the root `workspace` (`invocation.root-path`), for the paths in error texts.
    fn workspace_path(&self) -> String;
    /// `spawn.run-until("zygo", args, [], {set-env}, timeout_ms)`: `zygo` with `args`, stdin empty, the variables
    /// `set_env` set, in its own process group, stopped after `timeout_ms`.
    fn run_zygo(&self, args: &[String], set_env: &[(String, String)], timeout_ms: u64) -> Result<Output, String>;
    /// A monotonic time in ms (`clock.monotonic-ns`).
    fn monotonic_ms(&self) -> u64;
    /// The `[features]` key `key` is on for the session (`session.get` toggles, D21).
    fn toggle_on(&self, key: &str) -> bool;
}

/// The bindings of `zygo:host@1.1.0` that the component imports and exports.
#[cfg(target_arch = "wasm32")]
pub(crate) mod bindings {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit",
        inline: "
            package zygo:workspace;

            world workspace {
                import zygo:host/clock@1.1.0;
                import zygo:host/session@1.1.0;
                import zygo:host/member@1.1.0;
                import zygo:host/invocation@1.1.0;
                import zygo:host/spawn@1.1.0;
                import zygo:host/core-config@1.1.0;
                import zygo:host/lock@1.1.0;
                import zygo:host/probe@1.1.0;
                import zygo:host/git-ext@1.1.0;
                import zygo:host/sessions@1.1.0;
                import zygo:host/approvals@1.1.0;
                export zygo:host/tool@1.1.0;
                export zygo:host/config-check@1.1.0;
            }
        ",
        world: "zygo:workspace/workspace",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
        pub_export_macro: true,
        generate_all,
    });
}

/// The component: the bindings of `zygo:host@1.1.0` and the export `tool`.
#[cfg(target_arch = "wasm32")]
mod component {
    use std::path::Path;

    use crate::bindings::exports::zygo::host1_1_0::config_check;
    use crate::bindings::exports::zygo::host1_1_0::tool::{Guest, ToolDef, ToolResult};
    use crate::bindings::zygo::host1_1_0::{clock, core_config, invocation, member, session, spawn};

    use crate::{Host, Member, Output};

    /// The host of a component call.
    struct Wasm;

    impl Host for Wasm {
        fn member(&self) -> Option<Member> {
            member::get().map(|f| Member { workspace: f.workspace, pane: f.pane, direct: f.direct })
        }

        fn session_id(&self) -> String {
            session::get().id
        }

        fn workspace_path(&self) -> String {
            invocation::root_path("workspace").unwrap_or_else(|| "workspace".to_string())
        }

        fn run_zygo(&self, args: &[String], set_env: &[(String, String)], timeout_ms: u64) -> Result<Output, String> {
            let opts = spawn::Options { cwd: None, set_env: set_env.to_vec(), unset_env: Vec::new(), terminal: false };
            spawn::run_until("zygo", args, &[], &opts, timeout_ms).map(|o| Output { status: o.status, stdout: o.stdout, stderr: o.stderr })
        }

        fn monotonic_ms(&self) -> u64 {
            clock::monotonic_ns() / 1_000_000
        }

        fn toggle_on(&self, key: &str) -> bool {
            session::get().toggles.iter().any(|t| t == key)
        }
    }

    struct Workspace;

    impl Guest for Workspace {
        fn list() -> Vec<ToolDef> {
            crate::tool::list(&Wasm)
                .into_iter()
                .map(|d| ToolDef { name: d.name.to_string(), description: d.description.to_string(), input_schema: d.input_schema.to_string() })
                .collect()
        }

        fn call(name: String, args: String) -> ToolResult {
            match crate::tool::call(&Wasm, Path::new("workspace"), &name, &args) {
                Ok(text) => ToolResult { text, is_error: false },
                Err(text) => ToolResult { text, is_error: true },
            }
        }
    }

    impl config_check::Guest for Workspace {
        /// The check `name` on the session sections of the merged config; each violation in the host frame. A config
        /// that does not load gives no violation (the core reports it).
        fn check(name: String, _plugin_config: String) -> Vec<String> {
            use crate::zc::check::RepositoryLoadout as R;
            let section = |s: &str| core_config::section(s, core_config::Scope::Session);
            let Ok(cfg) = crate::zc::Config::from_sections(&section) else { return Vec::new() };
            let repository = match core_config::workspace_files() {
                Some(core_config::RepositoryLoadout::Added) => R::Added,
                Some(core_config::RepositoryLoadout::NotRead) => R::NotRead,
                Some(core_config::RepositoryLoadout::NotAdded) | None => R::NotAdded,
            };
            crate::zc::check::check(&name, &cfg, repository).iter().map(|v| v.frame()).collect()
        }
    }

    crate::bindings::export!(Workspace with_types_in crate::bindings);
}
