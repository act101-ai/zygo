//! The gate of the host against the Claude Code hook wiring goldens (host contract design HC§6.3, acceptance item
//! 10).

mod wiring_kinds;

use std::cell::Cell;
use std::collections::BTreeSet;

use wiring_kinds::{hook_names, view, KINDS};
use zygo_core::module::{declared, Contribution, HostCtx, Toggles};
use zygo_core::overrides::Overrides;
use zygo_core::Agent;

/// For each launch of `KINDS`, a declared hook is listed exactly when the stored settings file holds it.
///
/// The hooks that the test does not compare: none. `token` and `statusline` are not `hooks` entries, but each stored
/// file holds them under the known keys `apiKeyHelper` and `statusLine`, and `hook_names` reads them; the test proves
/// below that each declared hook is in at least one stored file.
#[test]
fn hostgate_hooks_equal_the_wiring_goldens() {
    let declared = declared(Contribution::Hook);
    let mut seen = BTreeSet::new();
    for launch in KINDS {
        let v = view(launch.kind);
        let config_reads = Cell::new(0);
        let config = |_: &str| {
            config_reads.set(config_reads.get() + 1);
            None
        };
        let view_source = || Some(&v);
        let overrides_source = || None::<&Overrides>;
        let ctx = HostCtx::new("claude-code".parse::<Agent>().unwrap(), true, Toggles::new(&config, &view_source, &overrides_source));
        let listed = ctx.listed_names(Contribution::Hook);
        let stored = hook_names(launch.file);
        for name in &declared {
            assert_eq!(listed.contains(name), stored.contains(*name), "{}: hook {name} (listed {listed:?}, stored {stored:?})", launch.kind);
        }
        for name in &stored {
            assert!(declared.contains(&name.as_str()), "{}: the stored hook {name} is not declared", launch.kind);
        }
        assert_eq!(config_reads.get(), 0, "{}: the view decides each gated hook", launch.kind);
        seen.extend(stored);
    }
    for name in &declared {
        assert!(seen.contains(*name), "the hook {name} is in no stored file, so the test does not compare it");
    }
}
