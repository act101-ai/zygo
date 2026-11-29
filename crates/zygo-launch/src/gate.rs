//! The release gate for a client below the conformance bar (K§6.2.7).

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

use zygo_core::ClientSpec;

use crate::env::Env;

pub use zygo_config::check::{preview_gate, PREVIEW_CLIENT};

/// The test seam of the release gate (feature `test-hooks` only): its value is one client id, whose descriptor the
/// gate reads with `supported = false`. The binary tests use it in place of a real client below the bar (K-C5).
#[cfg(feature = "test-hooks")]
pub const TEST_BELOW_BAR: &str = "ZYGO_TEST_BELOW_BAR";

/// The descriptor that the release gate reads for `spec`: `spec` itself. Under `test-hooks` only, a copy with
/// `supported = false` when `env` gives `ZYGO_TEST_BELOW_BAR` with the value `spec.id`.
pub fn gated_spec<'a>(spec: &'a ClientSpec, env: &dyn Fn(&str) -> Option<OsString>) -> Cow<'a, ClientSpec> {
    #[cfg(feature = "test-hooks")]
    if env(TEST_BELOW_BAR).is_some_and(|v| v == spec.id) {
        return Cow::Owned(ClientSpec { supported: false, ..spec.clone() });
    }
    #[cfg(not(feature = "test-hooks"))]
    let _ = env;
    Cow::Borrowed(spec)
}

/// K§6.2.7: the gate of one launch: [`preview_gate`] of the [`gated_spec`] of `spec`, with the value of
/// `ZYGO_PREVIEW_CLIENT` in `env` (a value that is not UTF-8 names no client).
pub fn launch_gate(spec: &ClientSpec, env: &Env) -> Result<(), String> {
    let lookup = |k: &str| env.get(k).map(OsStr::to_os_string);
    preview_gate(&gated_spec(spec, &lookup), env.get(PREVIEW_CLIENT).and_then(OsStr::to_str))
}
