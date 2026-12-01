//! The plan reader (status-line-design SL§6.6): one bounded read of a work graph,
//! `<root>/docs/work/<program>/graph.md` and `history.md`, and its derived values.
//!
//! The row rules follow `work_graph.py` of the act-lite `work-graph` skill (cited as
//! `WG:<line>`). Only the rules that the derived values need apply: no full check
//! of `WG:422-511` (SL§8). Each defect of SL§6.6 gives `None`. The module writes
//! nothing to the terminal.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The time for one status line read of the plan (SL§6.6 "Bounds").
pub const BUDGET: Duration = Duration::from_millis(200);

/// The largest `graph.md` or `history.md` that is read (SL§6.6 "Bounds").
pub const MAX_FILE: u64 = 1 << 20;

/// The most folders of `docs/work` that rule 3 of SL-D10 reads (SL§6.6 "Bounds").
pub const MAX_PROGRAMS: usize = 64;

/// The derived values of one work graph (SL§6.6 "What is derived", SL-G4).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Plan {
    /// The program: the name of the folder in `docs/work`.
    pub program: String,
    /// Rows of `graph.md` and `history.md` that are not `DROPPED(…)`.
    pub total: u32,
    /// Rows of `graph.md` and `history.md` that are `DONE`.
    pub done: u32,
    /// `IN-PROGRESS` ids of `graph.md`, in table order.
    pub running: Vec<String>,
    /// `BLOCKED(…)` ids of `graph.md`, in table order (SL-D14).
    pub blocked: Vec<String>,
    /// `TODO` or `PLANNED` ids of `graph.md` whose dependencies are all `DONE` (`WG:542-547`).
    pub ready: Vec<String>,
}

/// True when `s` is a program name (SL§6.7): 1 to 48 of `[A-Za-z0-9._-]`, the first not `.`.
pub fn program_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The main worktree root for a git common folder (SL§6.6 "Where"): the parent when
/// the final name is `.git`; `None` for any other folder (a bare `repo.git`, a
/// `worktrees/<name>` folder) or when no parent part exists.
pub fn root_of(common_dir: &Path) -> Option<PathBuf> {
    if common_dir.file_name()? != ".git" {
        return None;
    }
    let parent = common_dir.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(parent.to_path_buf())
}

/// The bytes of the regular file at `path`, at most `max` (SL§6.6 "Bounds").
///
/// The open rule is that of `read_regular` (`crates/zygo-core/src/overrides.rs:48-63`):
/// on unix `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, so a symbolic link at `path` is not
/// followed and a FIFO does not make the open wait; then the open file must be a
/// regular file. `None` for a missing file, any other entry, an error, or a file
/// above `max` bytes (at most `max + 1` bytes are read).
pub fn read_capped(path: &Path, max: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    }
    let f = o.open(path).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(max.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > max {
        return None;
    }
    Some(bytes)
}

/// The plan of `<root>/docs/work/<program>/` (SL§6.6). Stub.
pub fn read(_root: &Path, _program: &str, _until: Instant) -> Option<Plan> {
    None
}

/// The plan by rules 1 to 3 of SL-D10. Stub.
pub fn select(_root: &Path, _reported: Option<&str>, _work: Option<&str>, _until: Instant) -> Option<Plan> {
    None
}
