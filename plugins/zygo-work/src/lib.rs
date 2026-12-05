//! The plugin `zygo-work` (plugin host design PH§6.1 row `zygo-work`, PH-24): the modules `work_units`, `plan` and
//! `lead_edit` out of the binary. It gives the guards `scope`, `trailers`, `claims`, `repeat`, `dispositions` and
//! `lead` ([`guard`]).
//!
//! The code is the code of the crate `zygo-work` that the core does not call in process. On the build machine each
//! host call is the core's own system call ([`StdHost`]), so the tests of the moved code run there; in the component
//! each one is the host import that gives the same fact.

pub mod guard;
mod shell;

use std::path::{Path, PathBuf};

/// The host calls of the plugin.
pub trait Host {
    /// The facts of the core's work seam for this call (`work-units.facts`), as JSON text.
    fn facts(&self) -> Option<String>;
    /// The bytes of the file `rel` of the session folder (the `session` root of `zygo-work` is the session folder, D18).
    fn read_session(&self, rel: &str) -> Option<Vec<u8>>;
    /// The canonical form of an absolute path (`probe.realpath`).
    fn canonical(&self, p: &Path) -> Option<PathBuf>;
    /// The link text of an absolute path (`probe.read-link`).
    fn read_link(&self, p: &Path) -> Option<PathBuf>;
    /// Something is at the absolute path, links followed (`probe.stat`).
    fn exists(&self, p: &Path) -> bool;
    /// The last `max` bytes of the regular file at the absolute path (`work-units.read-tail`).
    fn read_tail(&self, p: &Path, max: u64) -> Option<String>;
}

/// The host of the build machine: the core's system calls, the session folder `session_dir` and the facts `facts`.
pub struct StdHost {
    pub session_dir: PathBuf,
    pub facts: Option<String>,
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
}

/// The bindings of `zygo:host@1.1.0` that the component imports and exports.
#[cfg(target_arch = "wasm32")]
pub(crate) mod bindings {
    zygo_plugin_api::wit_bindgen::generate!({
        path: "../../crates/zygo-plugin-host/wit",
        inline: "
            package zygo:work;

            world work {
                import zygo:host/probe@1.1.0;
                import zygo:host/work-units@1.1.0;
                export zygo:host/guard@1.1.0;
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
    use crate::bindings::zygo::host1_1_0::{probe, work_units};
    use crate::Host;

    /// The host of a component call.
    struct Wasm;

    impl Host for Wasm {
        fn facts(&self) -> Option<String> {
            work_units::facts()
        }

        fn read_session(&self, rel: &str) -> Option<Vec<u8>> {
            std::fs::read(Path::new("session").join(rel)).ok()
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

    crate::bindings::export!(Work with_types_in crate::bindings);
}
