//! The release gate for a client below the conformance bar (K§6.2.7).

use std::ffi::OsStr;

use zygo_core::ClientSpec;

use crate::env::Env;

pub use zygo_config::check::{preview_gate, PREVIEW_CLIENT};

/// K§6.2.7: the gate of one launch: [`preview_gate`] with the value of `ZYGO_PREVIEW_CLIENT` in `env` (a value that
/// is not UTF-8 names no client).
pub fn launch_gate(spec: &ClientSpec, env: &Env) -> Result<(), String> {
    preview_gate(spec, env.get(PREVIEW_CLIENT).and_then(OsStr::to_str))
}
