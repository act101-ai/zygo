//! The plugin `zygo-work` (plugin host design PH§6.1 row `zygo-work`, PH-24): the modules `work_units`, `plan` and
//! `lead_edit` out of the binary. It gives the guards `scope`, `trailers`, `claims`, `repeat`, `dispositions` and
//! `lead` ([`guard`]), the MCP tools `work_begin` and `plan_status` ([`tool`]), the hooks `work` ([`hook`]) and
//! `role-guard` ([`role_guard`]), the verbs `plan` and `lead-edit` ([`verb`]), the nine line 2 segments of the status
//! line ([`segment`]), the session-text sentence `trailer` ([`sentence`]), the metrics `units` and `guard_events`
//! ([`metric`]) and the config check `limits-lead-edit` ([`check`]).
//!
//! The code is the code of the crate `zygo-work` that the core does not call in process. On the build machine each
//! host call is the core's own system call ([`StdHost`]), so the tests of the moved code run there; in the component
//! each one is the host import that gives the same fact.

pub mod begin;
pub mod check;
pub mod file_lock;
pub mod fold;
pub mod guard;
pub mod hook;
pub mod lead;
pub mod metric;
pub mod plan_report;
pub mod repo;
pub mod role_guard;
pub mod segment;
pub mod sentence;
#[cfg(target_arch = "wasm32")]
pub mod sfs;
mod shell;
pub mod sys;
pub mod text;
pub mod tool;
pub mod verb;
pub mod wlog;

use std::path::{Path, PathBuf};

/// The host calls of the plugin.
pub trait Host {
    /// The facts of the core's work seam for this call (`work-units.facts`), as JSON text.
    fn facts(&self) -> Option<String>;
    /// The bytes of the file `rel` of the session folder (in the component through `session-files`, D64).
    fn read_session(&self, rel: &str) -> Option<Vec<u8>>;
    /// The canonical form of an absolute path (`probe.realpath`).
    fn canonical(&self, p: &Path) -> Option<PathBuf>;
    /// The link text of an absolute path (`probe.read-link`).
    fn read_link(&self, p: &Path) -> Option<PathBuf>;
    /// Something is at the absolute path, links followed (`probe.stat`).
    fn exists(&self, p: &Path) -> bool;
    /// The last `max` bytes of the regular file at the absolute path (`work-units.read-tail`).
    fn read_tail(&self, p: &Path, max: u64) -> Option<String>;
    /// The wall clock in seconds since the Unix epoch (`clock.wall-ms`).
    fn now_secs(&self) -> u64;
    /// The secret pass of §16.1 on one text with the patterns of the session config (`secrets.text-check`).
    fn text_secret(&self, text: &str) -> plan_report::Secret;
    /// Write the file `rel` of the session folder at once: a new file, then a rename over `rel`.
    fn write_session(&self, rel: &str, bytes: &[u8]) -> Result<(), String>;
}

/// The host of the build machine: the core's system calls, the session folder `session_dir`, the facts `facts`, the
/// clock `now` and the result `secret` of each secret pass.
pub struct StdHost {
    pub session_dir: PathBuf,
    pub facts: Option<String>,
    pub now: u64,
    pub secret: plan_report::Secret,
}

impl StdHost {
    /// The host of `session_dir` with no facts, the clock 0 and a clear secret pass.
    pub fn new(session_dir: PathBuf) -> StdHost {
        StdHost { session_dir, facts: None, now: 0, secret: plan_report::Secret::Clear }
    }
}

impl Host for StdHost {
    fn facts(&self) -> Option<String> {
        self.facts.clone()
    }

    fn read_session(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.session_dir.join(rel)).ok()
    }

    fn canonical(&self, p: &Path) -> Option<PathBuf> {
        p.is_absolute().then(|| p.canonicalize().ok()).flatten()
    }

    fn read_link(&self, p: &Path) -> Option<PathBuf> {
        p.is_absolute().then(|| std::fs::read_link(p).ok()).flatten()
    }

    fn exists(&self, p: &Path) -> bool {
        p.is_absolute() && p.exists()
    }

    fn read_tail(&self, p: &Path, max: u64) -> Option<String> {
        use std::io::{Read, Seek, SeekFrom};
        if !p.is_absolute() || !std::fs::metadata(p).ok()?.is_file() {
            return None;
        }
        let mut f = std::fs::File::open(p).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(max))).ok()?;
        let mut buf = Vec::new();
        f.take(max).read_to_end(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).into_owned())
    }

    fn now_secs(&self) -> u64 {
        self.now
    }

    fn text_secret(&self, _text: &str) -> plan_report::Secret {
        self.secret
    }

    fn write_session(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        write_atomic(&self.session_dir, rel, bytes)
    }
}

/// Write `<dir>/<rel>` at once: a new file `<dir>/.<rel>.tmp` with the bytes, then a rename over the target. In the
/// component `dir` is the session folder `session` and the host writes the file (`session-files.write`, D64).
#[cfg(target_arch = "wasm32")]
fn write_atomic(dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    sfs::write(&dir.join(rel), bytes).map_err(|e| e.to_string())
}

/// Write `<dir>/<rel>` at once: a new file `<dir>/.<rel>.tmp` with the bytes, then a rename over the target.
#[cfg(not(target_arch = "wasm32"))]
fn write_atomic(dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp = dir.join(format!(".{rel}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(rel)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// The bindings of `zygo:host@1.1.0` (and `probe@1.2.0`) that the component imports and exports.
#[cfg(target_arch = "wasm32")]
pub(crate) mod bindings {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit",
        inline: "
            package zygo:work;

            world work {
                import zygo:host/clock@1.1.0;
                import zygo:host/core-config@1.1.0;
                import zygo:host/probe@1.1.0;
                import zygo:host/probe@1.2.0;
                import zygo:host/secrets@1.1.0;
                import zygo:host/work-units@1.1.0;
                import zygo:host/invocation@1.1.0;
                import zygo:host/git-ext@1.1.0;
                import zygo:host/lock@1.1.0;
                import zygo:host/session-files@1.1.0;
                export zygo:host/guard@1.1.0;
                export zygo:host/hook@1.1.0;
                export zygo:host/tool@1.1.0;
                export zygo:host/config-check@1.1.0;
                export zygo:host/verb@1.1.0;
                export zygo:host/segment@1.1.0;
                export zygo:host/sentence@1.1.0;
                export zygo:host/metric@1.1.0;

            }
        ",
        world: "zygo:work/work",
        runtime_path: "zygo_plugin_api::wit_bindgen::rt",
        pub_export_macro: true,
        generate_all,
    });
}

/// The component: the host imports behind [`Host`] and the exports.
#[cfg(target_arch = "wasm32")]
mod component {
    use std::path::{Path, PathBuf};

    use crate::bindings::exports::zygo::host1_1_0::guard::{Guest, Level, ToolCall, Verdict};
    use crate::bindings::exports::zygo::host1_1_0::tool;
    use crate::bindings::zygo::host1_1_0::{clock, probe, secrets, work_units};
    use crate::Host;

    /// The host of a component call.
    struct Wasm;

    impl Host for Wasm {
        fn facts(&self) -> Option<String> {
            work_units::facts()
        }

        fn read_session(&self, rel: &str) -> Option<Vec<u8>> {
            crate::sfs::read(&Path::new("session").join(rel)).ok()
        }

        fn canonical(&self, p: &Path) -> Option<PathBuf> {
            probe::realpath(p.to_str()?).map(PathBuf::from)
        }

        fn read_link(&self, p: &Path) -> Option<PathBuf> {
            probe::read_link(p.to_str()?).map(PathBuf::from)
        }

        fn exists(&self, p: &Path) -> bool {
            p.to_str().is_some_and(|s| probe::stat(s, true).is_some())
        }

        fn read_tail(&self, p: &Path, max: u64) -> Option<String> {
            work_units::read_tail(p.to_str()?, max)
        }

        fn now_secs(&self) -> u64 {
            clock::wall_ms() / 1000
        }

        fn text_secret(&self, text: &str) -> crate::plan_report::Secret {
            match secrets::text_check(text) {
                secrets::Outcome::Clear => crate::plan_report::Secret::Clear,
                secrets::Outcome::Finding(_) => crate::plan_report::Secret::Finding,
                secrets::Outcome::CouldNotRun(_) => crate::plan_report::Secret::CouldNotRun,
            }
        }

        fn write_session(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
            crate::write_atomic(Path::new("session"), rel, bytes)
        }
    }

    struct Work;

    impl Guest for Work {
        fn check(name: String, call: ToolCall, level: Level) -> Verdict {
            let level = match level {
                Level::Monitor => crate::guard::Level::Monitor,
                Level::Notify => crate::guard::Level::Notify,
                Level::Enforce => crate::guard::Level::Enforce,
            };
            match crate::guard::check(&Wasm, &name, &call.tool, &call.input, level) {
                crate::guard::Verdict::Allow => Verdict::Allow,
                crate::guard::Verdict::Notify(t) => Verdict::Notify(t),
                crate::guard::Verdict::Deny(t) => Verdict::Deny(t),
            }
        }
    }

    impl tool::Guest for Work {
        fn list() -> Vec<tool::ToolDef> {
            crate::tool::list()
                .into_iter()
                .map(|d| tool::ToolDef { name: d.name.to_string(), description: d.description.to_string(), input_schema: d.input_schema.to_string() })
                .collect()
        }

        fn call(name: String, args: String) -> tool::ToolResult {
            match crate::tool::call(&Wasm, &name, &args) {
                Ok(text) => tool::ToolResult { text, is_error: false },
                Err(text) => tool::ToolResult { text, is_error: true },
            }
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::config_check::Guest for Work {
        /// The check `name` on the `[limits]` section of the session scope of the config; each violation in the host
        /// frame. A config that does not load gives no violation (the core reports it).
        fn check(name: String, _plugin_config: String) -> Vec<String> {
            use crate::bindings::zygo::host1_1_0::core_config;
            match core_config::section("limits", core_config::Scope::Session) {
                Ok(limits) => crate::check::check(&name, limits.as_deref()),
                Err(_) => Vec::new(),
            }
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::hook::Guest for Work {
        /// The hook `work` (`crate::hook`) with the facts of the core's work seam; the files of the session folder are
        /// `session/<file>`, reached through `session-files` (D64, `crate::sfs`).
        fn on_hook(name: String, _event: String, payload: String) -> Option<String> {
            match name.as_str() {
                "work" => {
                    let facts: crate::hook::Facts = work_units::facts().and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
                    let now = facts.now.unwrap_or((clock::wall_ms() / 1000) as i64);
                    let write_row = |row: &crate::fold::WorkUnitRow| work_units::write(&serde_json::to_string(row).map_err(|e| e.to_string())?);
                    let canonical = |p: &Path| Wasm.canonical(p);
                    let exists = |p: &Path| Wasm.exists(p);
                    let ctx = crate::hook::Ctx {
                        work_dir: Path::new("session").join("work"),
                        facts,
                        now,
                        write_row: &write_row,
                        canonical: &canonical,
                        exists: &exists,
                        warnings: Default::default(),
                    };
                    Some(crate::hook::run(&payload, &ctx))
                }
                "role-guard" => {
                    let facts = work_units::facts().and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
                    let now = (clock::wall_ms() / 1000) as i64;
                    Some(match crate::role_guard::run(&payload, &facts, Path::new("session"), now) {
                        Ok(reply) => serde_json::json!({"reply": reply, "warn": []}).to_string(),
                        Err(e) => format!("\n{e:#}"),
                    })
                }
                _ => Some(format!("\nzygo-work has no hook {name}")),
            }
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::verb::Guest for Work {
        /// The verb `name` (`crate::verb`) with the facts of the core's verb seam; the files of the session folder are
        /// `session/<file>`, reached through `session-files` (D64, `crate::sfs`).
        fn run(name: String, args: Vec<String>, _tty: bool) -> crate::bindings::exports::zygo::host1_1_0::verb::VerbOutput {
            let facts: crate::verb::Facts = work_units::facts().and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
            let o = crate::verb::run(&Wasm, Path::new("session"), &name, &args, &facts);
            crate::bindings::exports::zygo::host1_1_0::verb::VerbOutput { stdout: o.stdout, stderr: o.stderr, code: o.code }
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::segment::Guest for Work {
        /// A line 2 segment (`crate::segment`): its runs; line 2 has its own drop order (SL§6.8), so the drop priority
        /// is 0.
        fn render(name: String, status: String, _width: u32) -> Option<crate::bindings::exports::zygo::host1_1_0::segment::SegmentText> {
            crate::segment::render(&name, &status).map(|text| crate::bindings::exports::zygo::host1_1_0::segment::SegmentText { text, drop: 0 })
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::sentence::Guest for Work {
        fn sentence(name: String, _facts: String) -> Option<String> {
            crate::sentence::sentence(&name)
        }
    }

    impl crate::bindings::exports::zygo::host1_1_0::metric::Guest for Work {
        fn metric(name: String, rows: String) -> Vec<crate::bindings::exports::zygo::host1_1_0::metric::Count> {
            crate::metric::metric(&name, &rows)
                .into_iter()
                .map(|(name, value)| crate::bindings::exports::zygo::host1_1_0::metric::Count { name, value })
                .collect()
        }
    }

    crate::bindings::export!(Work with_types_in crate::bindings);
}
