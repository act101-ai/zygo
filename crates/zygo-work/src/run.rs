//! The execute run (`docs/specs/2026-11-30-lead-quick-edit-design.md` L§6.12, status line design SL§6.8, SL-D10): the
//! record `execute-run.json` in the session directory. It exists from the start of the `execute-work` skill by the
//! main loop until `/clear`.

use std::io::Read;
use std::path::Path;

/// The most bytes that a run record may hold.
const RUN_MAX: u64 = 64 * 1024;

/// The bytes of the regular file `file`, at most [`RUN_MAX`]; None for a path that is not a regular file, a file above
/// the bound or a file that cannot be read.
fn read_bounded(file: &Path) -> Option<Vec<u8>> {
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = open.open(file).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > RUN_MAX {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(RUN_MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > RUN_MAX {
        return None;
    }
    Some(bytes)
}

/// L§6.12: the name of the file in the session directory that marks an execute run. It exists from the start of the
/// `execute-work` skill by the main loop until `/clear`.
pub const RUN_FILE: &str = "execute-run.json";

/// L§6.12: the record of an execute run: the skill name that started it, the start time (Unix seconds) and the
/// graph of the run, when the prompt named one (status line design SL§6.6, SL-D10 rule 3).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub skill: String,
    #[serde(default)]
    pub started: i64,
    /// The graph of the run as the repo-relative path of its `graph.md`; a record of an older version has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<String>,
}

/// L§6.12: true for the name of the `execute-work` skill: `execute-work`, or `<plugin>:execute-work` with a plugin
/// name that is not empty and has no `:`.
pub fn is_execute_work(name: &str) -> bool {
    match name.split_once(':') {
        None => name == "execute-work",
        Some((plugin, rest)) => !plugin.is_empty() && rest == "execute-work",
    }
}

/// L§6.12: writes the run record (a new file and a rename) with the `graph` of the run, if any. A record that exists
/// is replaced.
pub fn start_run(session_dir: &Path, skill: &str, graph: Option<&str>) -> std::io::Result<()> {
    let run = Run { skill: skill.to_string(), started: time::OffsetDateTime::now_utc().unix_timestamp(), graph: graph.map(str::to_string) };
    let bytes = serde_json::to_vec(&run).map_err(std::io::Error::other)?;
    zygo_core::session_dir::write_atomic(&session_dir.join(RUN_FILE), &bytes).map_err(std::io::Error::other)
}

/// L§6.12: true while the session directory holds a run record that reads as [`Run`]. A record that cannot be read
/// (not a regular file, above 64 KiB, not the object) counts as no run. It writes nothing.
pub fn in_run(session_dir: &Path) -> bool {
    read_bounded(&session_dir.join(RUN_FILE)).is_some_and(|b| serde_json::from_slice::<Run>(&b).is_ok())
}

/// The `graph` of the run record (SL-D10 rule 3), when the record reads as [`Run`] and names one. It writes nothing.
pub fn run_graph(session_dir: &Path) -> Option<String> {
    serde_json::from_slice::<Run>(&read_bounded(&session_dir.join(RUN_FILE))?).ok()?.graph
}

/// L§6.12: deletes the run record. No record is no error.
pub fn end_run(session_dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(session_dir.join(RUN_FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}
