//! The plugin `zygo-mail` (plugin host design PH§6.1, PH-21): the module `mail` out of the binary. It gives the MCP
//! tools `mail_send`, `mail_read` and `mail_list` (M§8, M§8a item 2, M§9), the verb `mail` (the local forms of
//! `zygo mail ls|read|send` and `/zygo:mail`, M§8) and the line 1 segments `name` and `mail` (M§9a).
//!
//! The mail is today's maildir store (M§5): `<workspace root>/<id>/mail/<pane key>/{tmp,new,cur}/<ULID>.json`, with
//! `mail/lock` taken shared by a delivery and a read (M§5 P1) through `lock.acquire`, the lock of the core. The
//! wake after a send (M§7.3) is `zygo mail wake`; a send to `<name>@<host>` and the mail sync stay in the core until
//! PH-22 moves them (the core routes them before it calls this plugin).
//!
//! The logic is plain Rust over [`Host`] and a root folder, so its tests run on the build machine; only a `wasm32`
//! build has the component (`component`).

pub mod mail;
pub mod segments;
pub mod store;
pub mod text;
pub mod tools;
pub mod verb;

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
    /// `member.get`.
    fn member(&self) -> Option<Member>;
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
                export zygo:host/tool@1.1.0;
                export zygo:host/verb@1.1.0;
                export zygo:host/segment@1.1.0;
            }
        ",
        world: "zygo:mail/mail",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
        generate_all,
    });

    use std::path::Path;

    use exports::zygo::host1_1_0::segment::{Guest as SegmentGuest, SegmentText};
    use exports::zygo::host1_1_0::tool::{Guest as ToolGuest, ToolDef, ToolResult};
    use exports::zygo::host1_1_0::verb::{Guest as VerbGuest, VerbOutput};
    use zygo::host1_1_0::{clock, core_config, exec, lock, log, member};

    use crate::{Held, Host, Member};

    /// The host of a component call.
    struct Wasm;

    impl Host for Wasm {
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
            crate::max_unread_of(core_config::section("mail", core_config::Scope::User).ok().flatten().as_deref())
        }

        fn wake(&self, ws_id: &str, keys: &[String]) {
            let mut args = vec!["mail".to_string(), "wake".to_string(), "--ws-id".to_string(), ws_id.to_string()];
            args.extend(keys.iter().cloned());
            match exec::run("zygo", &args, &[]) {
                Ok(o) if o.status == 0 => {}
                Ok(o) => log::write(&format!("mail wake: exit {}: {}", o.status, String::from_utf8_lossy(&o.stderr).trim_end())),
                Err(e) => log::write(&format!("mail wake: {e}")),
            }
        }

        fn member(&self) -> Option<Member> {
            member::get().map(|f| Member { workspace: f.workspace, pane: f.pane, direct: f.direct, mail: f.mail })
        }
    }

    /// The root `workspace` (PH§6.6): the workspace state folder.
    fn root() -> &'static Path {
        Path::new("workspace")
    }

    struct Mail;

    impl ToolGuest for Mail {
        fn list() -> Vec<ToolDef> {
            crate::tools::list(&Wasm)
                .into_iter()
                .map(|d| ToolDef { name: d.name.to_string(), description: d.description, input_schema: d.input_schema.to_string() })
                .collect()
        }

        fn call(name: String, args: String) -> ToolResult {
            match crate::tools::call(&Wasm, root(), &name, &args) {
                Ok(text) => ToolResult { text, is_error: false },
                Err(text) => ToolResult { text, is_error: true },
            }
        }
    }

    impl VerbGuest for Mail {
        fn run(name: String, args: Vec<String>, _tty: bool) -> VerbOutput {
            let o = crate::verb::run(&Wasm, root(), &name, &args);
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
