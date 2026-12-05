//! The git calls of the mail sync: the hardened builder plus the maintenance overrides (S-C4), run under the
//! bounded runner with a deadline (S§8.7), through the host import `git-ext` (D46).

use std::path::Path;
use std::time::Instant;

use crate::sync::sys::{self, Builder, Flow, RunError, Streamed, Whole};

/// S-C4: the maintenance overrides that follow `git_command` (the hardened builder of the host).
pub const MAINTENANCE: [&str; 6] = ["-c", "gc.auto=0", "-c", "maintenance.auto=false", "-c", "fetch.writeCommitGraph=false"];

/// `MAINTENANCE` then `args`.
pub fn sync_args<'a>(args: &[&'a str]) -> Vec<&'a str> {
    MAINTENANCE.iter().copied().chain(args.iter().copied()).collect()
}

/// S§8.7: `git <args>` in `cwd` through the hardened builder and the overrides, whole mode, ended at `deadline`.
pub fn run(cwd: &Path, args: &[&str], deadline: Instant) -> Result<Whole, RunError> {
    sys::run_whole(Builder::Hardened, Some(cwd), &sync_args(args), &[], deadline)
}

/// S§8.7: `git <args>` in `cwd` through the hardened builder and the overrides, stream mode: `each` gets each
/// NUL-ended entry of stdout.
pub fn stream(cwd: &Path, args: &[&str], deadline: Instant, each: &mut dyn FnMut(&[u8]) -> Flow) -> Result<Streamed, RunError> {
    sys::run_stream(Builder::Hardened, Some(cwd), &sync_args(args), deadline, each)
}

/// S§8.7: true when some non-empty needle occurs in `hay` under ASCII case folding (git runs with `LC_ALL=C`).
/// `hay` need not be UTF-8; an empty needle matches nothing.
pub fn has_text(hay: &[u8], needles: &[&str]) -> bool {
    needles.iter().map(|n| n.as_bytes()).filter(|n| !n.is_empty()).any(|n| hay.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
}
