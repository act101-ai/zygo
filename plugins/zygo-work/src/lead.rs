//! Lead quick edit for the hook `role-guard` (`docs/specs/2026-11-30-lead-quick-edit-design.md`, `L§n`; PH-24): the
//! line measure, the count of a checkout against its `HEAD` (L§6.2), the size of one edit call (L§6.3) and the
//! decision (L§6.4 steps 2 to 13), and the run record (L§6.12). The code of `crates/zygo-work/src/lead_edit.rs`; the
//! core keeps that file for its callers in process (the reset of `zygo lead-edit`, the start hook, the prompt hook,
//! the HUD). In the component git runs through `git-ext`, and each file outside the roots is read through `probe` and
//! `work-units.read-file` ([`crate::sys`]).

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::repo::RunError;
use crate::sys::{self, Kind, Prog};

/// L§6.5: the one deadline of the guard, for its git calls and its file reads.
pub const BOUND: Duration = Duration::from_secs(5);
/// L§6.2, L§6.4 step 8: the most bytes that the guard reads of one file, and the largest content after the call.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// L§6.3: above this product of the two line numbers, `changed_lines` gives their sum.
const LCS_MAX: u64 = 16_000_000;
/// L§6.2: a NUL byte in this many first bytes makes a content binary.
const BINARY_HEAD: usize = 8000;

pub const INCOMPLETE: &str = "the tool input is not complete";
pub const SYMLINK: &str = "the file is a symbolic link";
pub const NO_MEASURE: &str = "this tool has no measure";
pub const UNREADABLE: &str = "the file cannot be read";
pub const NOT_COMPUTED: &str = "the edit cannot be computed";
pub const IGNORED: &str = "git ignores the file";
/// L§6.4 step 3b: the target is in a folder that holds the limit, the role or the config of zygo.
pub const OWN_DATA: &str = "the file is zygo's own data";
/// L§6.2: a G3 row with no numbers for a file that is not binary by zygo's own test.
pub const NO_LINE_COUNT: &str = "git gives no line count for a text file";
/// The deadline passed in work that is not a git call: the read of the new files, or the replacement of an `Edit`.
pub const TIMED_OUT: &str = "timed out";
/// L§6.2: the one git message that means "the target is in no git work tree" (under `LC_ALL=C`).
const NOT_A_REPOSITORY: &str = "not a git repository (or any";
/// The scan of an `Edit` for its `old_string` checks the deadline each time it has read this many bytes of the file.
const SCAN_STEP: usize = 64 * 1024;

/// L§6.11: the name of the file in the session directory that holds the base of each checkout.
pub const BASE_FILE: &str = "lead-edit-base.json";

/// L§6.11: the base of one checkout: the count at the reset, and the `HEAD` commit id that the count was against.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Base {
    pub head: String,
    pub lines: u64,
    pub files: u64,
}

/// The most bytes of [`BASE_FILE`] that are read. A larger file is no base.
const BASE_MAX: u64 = 64 * 1024;

/// The entries of [`BASE_FILE`]: the canonical top directory of each checkout and its base. None (no base, the
/// stricter result) for no file, a path that is not a regular file, a file above [`BASE_MAX`], a file that cannot be
/// read, or text that is not the object of L§6.11.
///
/// The path is opened one time and each test is on the open handle, so a change of the path after the open has no
/// effect. On Unix the open does not follow a link at the path and does not wait: a FIFO there opens at once, is not a
/// regular file and is not read. At most [`BASE_MAX`] bytes and one more are read; a file that grew above the bound
/// after the test of its size is no base.
fn base_map(file: &Path) -> Option<BTreeMap<String, Base>> {
    serde_json::from_slice(&read_bounded(file)?).ok()
}

/// The bytes of the regular file `file`, at most [`BASE_MAX`]; None by the rules of [`base_map`]. In the component the
/// host reads the session file (`session-files.read-at`, D64): no link followed, no FIFO waited on, a file that is
/// not a regular file refused.
#[cfg(target_arch = "wasm32")]
fn read_bounded(file: &Path) -> Option<Vec<u8>> {
    let (size, bytes) = crate::sfs::read_at(file, 0, BASE_MAX + 1).ok()??;
    (size <= BASE_MAX && bytes.len() as u64 <= BASE_MAX).then_some(bytes)
}

/// The bytes of the regular file `file`, at most [`BASE_MAX`]; None by the rules of [`base_map`].
#[cfg(not(target_arch = "wasm32"))]
fn read_bounded(file: &Path) -> Option<Vec<u8>> {
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    // WASI: a link at the path is refused by its metadata before the open.
    #[cfg(not(unix))]
    if std::fs::symlink_metadata(file).ok()?.file_type().is_symlink() {
        return None;
    }
    let file = open.open(file).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > BASE_MAX {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(BASE_MAX + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > BASE_MAX {
        return None;
    }
    Some(bytes)
}

/// L§6.11: the base entry of the checkout `top` in the session directory. None for no file, a path that is not a
/// regular file, a file above 64 KiB, a file that cannot be read, text that is not the object of L§6.11, or no entry
/// for `top`. It writes nothing.
pub fn read_base(session_dir: &Path, top: &Path) -> Option<Base> {
    base_map(&session_dir.join(BASE_FILE))?.remove(top.to_str()?)
}

/// L§6.11: writes the base of the checkout `top` in the session directory (a new file and a rename); the entries of
/// the other checkouts stay.
pub fn write_base(session_dir: &Path, top: &Path, base: &Base) -> Result<(), String> {
    let key = top.to_str().ok_or_else(|| "the top directory is not UTF-8".to_string())?;
    let mut map = base_map(&session_dir.join(BASE_FILE)).unwrap_or_default();
    map.insert(key.to_string(), base.clone());
    let bytes = serde_json::to_vec(&map).map_err(|e| e.to_string())?;
    crate::write_atomic(session_dir, BASE_FILE, &bytes)
}

/// L§6.12: the name of the file in the session directory that marks an execute run. It exists from the start of the
/// `execute-work` skill by the main loop until `/clear`.
pub const RUN_FILE: &str = "execute-run.json";

/// L§6.12: the record of an execute run: the skill name that started it and the start time (Unix seconds).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub skill: String,
    #[serde(default)]
    pub started: i64,
    /// The graph of the run, as the core writes it (kept when the record is written again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<String>,
    /// L§6.4 step 9a: a write through a planning path changed a file with more than one link (the link was made after
    /// the pre-check). From then on no planning path is exempt in this run: each edit is counted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exempt_broken: bool,
}

/// L§6.12: true for the name of the `execute-work` skill: `execute-work`, or `<plugin>:execute-work` with a plugin
/// name that is not empty and has no `:`.
pub fn is_execute_work(name: &str) -> bool {
    match name.split_once(':') {
        None => name == "execute-work",
        Some((plugin, rest)) => !plugin.is_empty() && rest == "execute-work",
    }
}

/// L§6.12: writes the run record (a new file and a rename). A record that exists is replaced.
pub fn start_run(session_dir: &Path, skill: &str, now: i64) -> Result<(), String> {
    let run = Run { skill: skill.to_string(), started: now, graph: None, exempt_broken: false };
    let bytes = serde_json::to_vec(&run).map_err(|e| e.to_string())?;
    crate::write_atomic(session_dir, RUN_FILE, &bytes)
}

/// L§6.12: true while the session directory holds a run record that reads as [`Run`]. A record that cannot be read
/// (not a regular file, above 64 KiB, not the object) counts as no run. It writes nothing.
pub fn in_run(session_dir: &Path) -> bool {
    read_bounded(&session_dir.join(RUN_FILE)).is_some_and(|b| serde_json::from_slice::<Run>(&b).is_ok())
}

/// The run record, when the session directory holds one that reads as [`Run`].
fn read_run(session_dir: &Path) -> Option<Run> {
    serde_json::from_slice(&read_bounded(&session_dir.join(RUN_FILE))?).ok()
}

/// L§6.4 step 9a: true when [`note_written`] found that the planning exemption did not hold in this run.
fn exemption_broken(session_dir: &Path) -> bool {
    read_run(session_dir).is_some_and(|r| r.exempt_broken)
}

/// L§6.4 step 9a, the post-tool step: `target` was written by a permitted lead edit. When it is a planning path that
/// now has more than one hard link, the pre-check missed a link made before the write: the write changed a counted
/// file and was not measured. The run record notes it, and the next guard call counts each edit. A target that git
/// cannot place, or a session with no run record, notes nothing.
pub fn note_written(session_dir: &Path, target: &Path, deadline: Instant) {
    let Some(mut run) = read_run(session_dir).filter(|r| !r.exempt_broken) else { return };
    let Ok(Found::In(place)) = locate(target, deadline) else { return };
    if planning(place.rel.as_bytes()) && !sole_link(&place.top.join(&place.rel)) {
        run.exempt_broken = true;
        if let Ok(bytes) = serde_json::to_vec(&run) {
            let _ = crate::write_atomic(session_dir, RUN_FILE, &bytes);
        }
    }
}

/// L§6.7: `limits.lead_edit_lines` and `limits.lead_edit_files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub lines: u32,
    pub files: u32,
}

/// L§5: changed lines and changed files of one checkout against its `HEAD`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub lines: u64,
    pub files: u64,
}

/// The result of [`count`] for a target that git answered for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measured {
    /// The target is in no git work tree (L§6.2, the exact test).
    Outside,
    Inside(Count),
}

/// L§6.4: the result for one lead call. `NoCount` holds the reason of the text T3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Permit,
    /// The total of changed lines (L§6.3) is above `limit`.
    OverLines {
        lines: u64,
        limit: u32,
    },
    /// The total of changed files (L§6.3) is above `limit`.
    OverFiles {
        files: u64,
        limit: u32,
    },
    NoCount(String),
}

/// L§5: the number of lines of `bytes`. A line ends with `\n`; a last run without `\n` is a line when it is not empty.
pub fn lines(bytes: &[u8]) -> u64 {
    let ends = bytes.iter().filter(|b| **b == b'\n').count() as u64;
    match bytes.last() {
        None | Some(b'\n') => ends,
        Some(_) => ends + 1,
    }
}

fn binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_HEAD)].contains(&0)
}

/// L§6.3: the changed lines between `before` and `after`: `lines(before) + lines(after) - 2 × LCS`, with the lines
/// compared as bytes with their line end. The common lines at the start and at the end are removed first; above the
/// 16,000,000 product of the two remaining line numbers the result is their sum. A binary content gives 0.
pub fn changed_lines(before: &[u8], after: &[u8]) -> u64 {
    if binary(before) || binary(after) {
        return 0;
    }
    let a: Vec<&[u8]> = before.split_inclusive(|b| *b == b'\n').collect();
    let b: Vec<&[u8]> = after.split_inclusive(|b| *b == b'\n').collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[head..], &b[head..]);
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    let (n, m) = (a.len() as u64, b.len() as u64);
    if n == 0 || m == 0 || n.saturating_mul(m) > LCS_MAX {
        return n + m;
    }
    // The longest common subsequence, two rows of the table at a time.
    let mut prev = vec![0u32; b.len() + 1];
    let mut row = vec![0u32; b.len() + 1];
    for x in a {
        for (j, y) in b.iter().enumerate() {
            row[j + 1] = if x == y { prev[j] + 1 } else { prev[j + 1].max(row[j]) };
        }
        std::mem::swap(&mut prev, &mut row);
    }
    n + m - 2 * u64::from(prev[b.len()])
}

/// The text of T3 for a git call that did not give its result (L§6.4 step 10).
fn git_reason(call: &str, why: RunError) -> String {
    format!("git {call}: {}", why.reason())
}

/// The checkout that holds a target: its canonical top directory and the target path below it, with `/` between
/// the parts.
struct Place {
    top: PathBuf,
    rel: String,
}

enum Found {
    Outside,
    In(Place),
}

/// `path` with the symbolic links of its nearest ancestor that exists resolved (the path itself, when it exists), and
/// the rest of the path after it. None when no ancestor resolves (a relative path).
fn resolved(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|a| Some(sys::canonical(a).ok()?.join(path.strip_prefix(a).ok()?)))
}

/// L§6.4 step 3b: true when `target` is one of `own` or is below one, with both sides resolved, so a link into a
/// folder of zygo's own data is found too. A target that does not resolve counts as zygo's own data (fail closed).
fn own_data(target: &Path, own: &[PathBuf]) -> bool {
    let Some(target) = resolved(target) else { return true };
    own.iter().filter_map(|root| resolved(root)).any(|root| target.starts_with(root))
}

/// The `GIT_TRACE*` names that the component sets to `0` in place of their removal (the host's git builder passes
/// the caller's `GIT_TRACE*` variables; the component cannot list them).
#[cfg(target_arch = "wasm32")]
const TRACES: [&str; 10] = [
    "GIT_TRACE",
    "GIT_TRACE2",
    "GIT_TRACE2_EVENT",
    "GIT_TRACE2_PERF",
    "GIT_TRACE_PACKET",
    "GIT_TRACE_PACK_ACCESS",
    "GIT_TRACE_PERFORMANCE",
    "GIT_TRACE_SETUP",
    "GIT_TRACE_SHALLOW",
    "GIT_TRACE_CURL",
];

/// A git call of the guard: the pinned runner (L-C2) without the caller's `GIT_CEILING_DIRECTORIES` and `GIT_TRACE*`
/// (a ceiling stops the repository discovery; a trace writes more stderr lines). In the component the ceiling is set
/// empty and each trace name of [`TRACES`] is set to `0`.
fn guard_git(dir: &Path, args: &[&str]) -> Prog {
    let mut p = crate::repo::git_prog().args(["-c", "core.fsmonitor=false", "-C"]).arg(dir.to_string_lossy()).args(args);
    p = p.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(not(target_arch = "wasm32"))]
    {
        p = p.env_remove("GIT_CEILING_DIRECTORIES");
        for (k, _) in std::env::vars_os() {
            if let Some(k) = k.to_str().filter(|k| k.starts_with("GIT_TRACE")) {
                p = p.env_remove(k);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        p = p.env("GIT_CEILING_DIRECTORIES", "");
        for k in TRACES {
            p = p.env(k, "0");
        }
    }
    p
}

/// The run of a git call of the guard until `deadline`: the error of a call that did not end.
fn ran(p: &Prog, deadline: Instant) -> Result<sys::Ran, RunError> {
    sys::run(p, deadline).map_err(|e| if e == "timed out" { RunError::TimedOut } else { RunError::NotRun })
}

/// True when `dir` or one of its ancestors has a `.git` entry, or an entry there that cannot be examined. git said
/// "not a git repository" for `dir`; with such an entry above the target that answer can come from a repository that
/// git cannot read (a `.git` folder with no permission), so it is not "outside a repository".
fn git_entry_above(dir: &Path) -> bool {
    dir.ancestors().any(|a| match sys::kind(&a.join(".git"), false) {
        Ok(_) => true,
        Err(e) => e != std::io::ErrorKind::NotFound,
    })
}

/// The command of G1 (L§6.2). `GIT_DISCOVERY_ACROSS_FILESYSTEM=1`: the discovery does not stop at a mount point, so a
/// mount point in a work tree is not "outside a repository".
fn g1(dir: &Path) -> Prog {
    guard_git(dir, &["rev-parse", "--path-format=absolute", "--show-toplevel"]).env("GIT_DISCOVERY_ACROSS_FILESYSTEM", "1")
}

/// L§6.2, the exact test: the stderr of a G1 that did not exit with 0 is one line that holds
/// `not a git repository (or any`. A second line (a warning, the mount-point line) makes it a failure.
fn outside(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim_end_matches(['\n', '\r']);
    !text.contains('\n') && text.contains(NOT_A_REPOSITORY)
}

/// The call G1 (L§6.2) for the canonical directory `dir`: the canonical top directory of the checkout that holds it.
/// None is "outside a repository", which is only the result of [`outside`] with no `.git` entry above `dir`; each
/// other result that is not a top directory is an error with the reason of T3.
fn top_of(dir: &Path, deadline: Instant) -> Result<Option<PathBuf>, String> {
    let failed = || git_reason("rev-parse", RunError::Failed);
    let out = match ran(&g1(dir), deadline) {
        Ok(r) if r.success() => String::from_utf8(r.out).map_err(|_| failed())?,
        Ok(r) if outside(&r.err) && !git_entry_above(dir) => return Ok(None),
        Ok(_) => return Err(failed()),
        Err(e) => return Err(git_reason("rev-parse", e)),
    };
    let top = out.lines().next().filter(|l| !l.is_empty()).ok_or_else(failed)?;
    sys::canonical(Path::new(top)).map(Some).map_err(|_| failed())
}

/// G1 (L§6.2). A target with a `..` component is a failure before any git call: the nearest ancestor that exists
/// could be outside the repository that the path names. `dir` is the nearest ancestor directory of `target` that
/// exists. `Outside` is only the result of [`outside`]; each other result that is not a top directory holding the
/// target is an error with the reason of T3.
fn locate(target: &Path, deadline: Instant) -> Result<Found, String> {
    let failed = || git_reason("rev-parse", RunError::Failed);
    if target.components().any(|c| c == Component::ParentDir) {
        return Err(failed());
    }
    let dir = target.ancestors().skip(1).find(|d| sys::is_dir(d)).ok_or(INCOMPLETE)?;
    let rest = target.strip_prefix(dir).map_err(|_| failed())?;
    let dir = sys::canonical(dir).map_err(|_| failed())?;
    let Some(top) = top_of(&dir, deadline)? else { return Ok(Found::Outside) };
    let mut parts: Vec<&str> = Vec::new();
    let below = dir.strip_prefix(&top).map_err(|_| failed())?;
    for part in below.components().chain(rest.components()) {
        match part {
            Component::Normal(p) => parts.push(p.to_str().ok_or_else(failed)?),
            Component::CurDir => {}
            _ => return Err(failed()),
        }
    }
    if parts.is_empty() {
        return Err(failed());
    }
    Ok(Found::In(Place { top, rel: parts.join("/") }))
}

/// The whole stdout and the exit of one git call of G2 to G4 (`zygo_work::repo::Ran`).
struct Ran {
    ok: bool,
    code: Option<i32>,
    out: Vec<u8>,
}

/// One git call of G2 to G4 through the pinned runner (L-C2): the whole stdout and the exit status.
fn run(top: &Path, call: &str, args: &[&str], deadline: Instant) -> Result<Ran, String> {
    let r = ran(&guard_git(top, args), deadline).map_err(|e| git_reason(call, e))?;
    Ok(Ran { ok: r.success(), code: r.code, out: r.out })
}

/// L§6.11: the commit id of `HEAD` in the checkout `top`. A call that does not exit with 0, or that gives no id, is
/// `git rev-parse: failed`.
fn head(top: &Path, deadline: Instant) -> Result<String, String> {
    let failed = || git_reason("rev-parse", RunError::Failed);
    let ran = run(top, "rev-parse", &["rev-parse", "HEAD"], deadline)?;
    if !ran.ok {
        return Err(failed());
    }
    let out = String::from_utf8(ran.out).map_err(|_| failed())?;
    out.lines().next().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).ok_or_else(failed)
}

/// G2 (L§6.2): true when git ignores `rel`. Exit 0 is "ignored", exit 1 is "not ignored"; each other exit is a failure.
fn ignored(place: &Place, deadline: Instant) -> Result<bool, String> {
    let ran = run(&place.top, "check-ignore", &["check-ignore", "-q", "--", &place.rel], deadline)?;
    match ran.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_reason("check-ignore", RunError::Failed)),
    }
}

/// L§5: the planning folders. A lead edit below one is permitted and is not counted (operator, 2026-12-08).
const PLANNING: [&str; 2] = ["docs/work", "docs/specs"];

/// True when `rel` (a path below the checkout top, `/` between components) is below one of [`PLANNING`], compared by
/// component: `docs/workshop/x.md` is not.
fn planning(rel: &[u8]) -> bool {
    let parts: Vec<&[u8]> = rel.split(|b| *b == b'/').collect();
    parts.len() > 2 && PLANNING.iter().any(|dir| dir.split('/').zip(&parts).all(|(a, b)| a.as_bytes() == *b))
}

/// False for an existing file that has more than one hard link: `docs/work/x.md` can be `src/lib.rs`. A target that is
/// not there yet is true, and so is one on a system with no link count (the path alone decides). In the component the
/// count is `probe.link-count`.
fn sole_link(target: &Path) -> bool {
    sys::link_count(target).is_none_or(|n| n <= 1)
}

/// The state of a checkout against its `HEAD`: each tracked file that differs with its changed lines (G3), and each
/// file that is not tracked and not ignored (G4). Paths are git's bytes, relative to the top directory.
struct Tree {
    tracked: Vec<(Vec<u8>, u64)>,
    new: Vec<Vec<u8>>,
}

impl Tree {
    fn files(&self) -> u64 {
        (self.tracked.len() + self.new.len()) as u64
    }

    fn holds(&self, rel: &str) -> bool {
        let rel = rel.as_bytes();
        self.tracked.iter().any(|(p, _)| p == rel) || self.new.iter().any(|p| p == rel)
    }

    /// The changed lines of the count. This reads each new file, at most [`MAX_BYTES`] of it. The deadline is checked
    /// before each file: [`TIMED_OUT`]. A new file that cannot be read: [`UNREADABLE`].
    fn lines(&self, top: &Path, deadline: Instant) -> Result<u64, String> {
        let mut total: u64 = self.tracked.iter().map(|(_, n)| n).sum();
        for rel in &self.new {
            if Instant::now() >= deadline {
                return Err(TIMED_OUT.into());
            }
            total += new_file_lines(top, rel)?;
        }
        Ok(total)
    }
}

/// G3 and G4 (L§6.2).
fn tree(top: &Path, deadline: Instant) -> Result<Tree, String> {
    let failed = |call| git_reason(call, RunError::Failed);
    let diff = run(
        top,
        "diff",
        &["diff", "HEAD", "--numstat", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", "--ignore-submodules=all"],
        deadline,
    )?;
    if !diff.ok {
        return Err(failed("diff"));
    }
    let mut tracked = Vec::new();
    for row in diff.out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        // `<added>\t<removed>\t<path>`; a binary file has `-` for each number.
        let mut cells = row.splitn(3, |b| *b == b'\t');
        let (Some(added), Some(removed), Some(path)) = (cells.next(), cells.next(), cells.next()) else { return Err(failed("diff")) };
        if planning(path) {
            continue;
        }
        if added == b"-" && removed == b"-" {
            // git gives no numbers (a binary file by git's test, or the attribute `-diff` or `binary`).
            if Instant::now() >= deadline {
                return Err(TIMED_OUT.into());
            }
            no_numbers_row(top, path)?;
            tracked.push((path.to_vec(), 0));
            continue;
        }
        let number = |cell: &[u8]| std::str::from_utf8(cell).ok()?.parse::<u64>().ok();
        let (Some(added), Some(removed)) = (number(added), number(removed)) else { return Err(failed("diff")) };
        tracked.push((path.to_vec(), added + removed));
    }
    let others = run(top, "ls-files", &["ls-files", "--others", "--exclude-standard", "-z"], deadline)?;
    if !others.ok {
        return Err(failed("ls-files"));
    }
    // An entry that ends in `/` is a nested repository: not counted.
    let new = others.out.split(|b| *b == 0).filter(|e| !e.is_empty() && !e.ends_with(b"/") && !planning(e)).map(<[u8]>::to_vec).collect();
    Ok(Tree { tracked, new })
}

/// L§6.2: a G3 row `-\t-`. The file is 1 file and 0 lines only when its working-tree content is binary by zygo's own
/// test (a NUL byte in the first 8000 bytes). A text file, a file that is not there (deleted: its content cannot be
/// tested without a read of the `HEAD` blob) and a file that is not a regular file give no count:
/// [`NO_LINE_COUNT`]. A file that cannot be read: [`UNREADABLE`].
fn no_numbers_row(top: &Path, rel: &[u8]) -> Result<(), String> {
    let path = rel_path(rel).map(|r| top.join(r)).ok_or(NO_LINE_COUNT)?;
    let head = match sys::read_file(&path, BINARY_HEAD as u64 - 1) {
        Ok(head) => head,
        Err(std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput) => return Err(NO_LINE_COUNT.into()),
        Err(_) => return Err(UNREADABLE.into()),
    };
    if binary(&head) {
        Ok(())
    } else {
        Err(NO_LINE_COUNT.into())
    }
}

#[cfg(unix)]
fn rel_path(rel: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(rel)))
}

#[cfg(not(unix))]
fn rel_path(rel: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(rel).ok().map(PathBuf::from)
}

/// The lines of one file that is not tracked: all the lines of the first [`MAX_BYTES`] of a regular file, 0 for a
/// binary file. A symbolic link is not followed and is 1 line (git stores the link text). A file that is not there
/// now (removed after G4) is 0. Each other error is [`UNREADABLE`]: the lines of a file that is in the count are not
/// known, so there is no count.
fn new_file_lines(top: &Path, rel: &[u8]) -> Result<u64, String> {
    let path = rel_path(rel).map(|r| top.join(r)).ok_or(UNREADABLE)?;
    match sys::kind(&path, false) {
        Ok(Kind::Link) => return Ok(1),
        Ok(Kind::File) => {}
        Ok(_) => return Ok(0),
        Err(std::io::ErrorKind::NotFound) => return Ok(0),
        Err(_) => return Err(UNREADABLE.into()),
    }
    let bytes = match sys::read_file(&path, MAX_BYTES - 1) {
        Ok(bytes) => bytes,
        Err(std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput) => return Ok(0),
        Err(_) => return Err(UNREADABLE.into()),
    };
    Ok(if binary(&bytes) { 0 } else { lines(&bytes) })
}

/// A search for the occurrences of `needle` (not empty) in `hay` that do not overlap, in order (Knuth-Morris-Pratt:
/// each byte of `hay` is read one time, whatever the two texts are, UTF-8 or not). The clock is asked before the
/// first byte and then each time [`SCAN_STEP`] more bytes are read.
struct Scan<'a> {
    hay: &'a [u8],
    needle: &'a [u8],
    /// For each prefix of `needle`, the length of its longest proper prefix that is also its suffix.
    fail: Vec<usize>,
    /// The next byte of `hay` to read.
    at: usize,
    /// The bytes to read before the next question to the clock.
    left: usize,
}

impl<'a> Scan<'a> {
    fn new(hay: &'a [u8], needle: &'a [u8]) -> Self {
        let mut fail = vec![0; needle.len()];
        let mut k = 0;
        for i in 1..needle.len() {
            while k > 0 && needle[i] != needle[k] {
                k = fail[k - 1];
            }
            if needle[i] == needle[k] {
                k += 1;
            }
            fail[i] = k;
        }
        Scan { hay, needle, fail, at: 0, left: 0 }
    }

    /// The start of the next occurrence after the last one, or none at the end of `hay`. [`TIMED_OUT`] when `passed`
    /// says that the deadline passed.
    fn next(&mut self, passed: &mut dyn FnMut() -> bool) -> Result<Option<usize>, String> {
        let mut k = 0;
        while self.at < self.hay.len() {
            if self.left == 0 {
                if passed() {
                    return Err(TIMED_OUT.into());
                }
                self.left = SCAN_STEP;
            }
            self.left -= 1;
            let byte = self.hay[self.at];
            while k > 0 && byte != self.needle[k] {
                k = self.fail[k - 1];
            }
            if byte == self.needle[k] {
                k += 1;
            }
            self.at += 1;
            if k == self.needle.len() {
                return Ok(Some(self.at - k));
            }
        }
        Ok(None)
    }
}

/// `content` with the first occurrence of `old` replaced by `new`, or each occurrence when `all`; none when `old` is
/// empty or is not in `content`. The errors: [`TIMED_OUT`] when the deadline passes in the scan (found or not), and
/// [`UNREADABLE`] as soon as the result is larger than [`MAX_BYTES`].
fn replaced(content: &[u8], old: &[u8], new: &[u8], all: bool, deadline: Instant) -> Result<Option<Vec<u8>>, String> {
    replaced_with(content, old, new, all, &mut || Instant::now() >= deadline)
}

/// [`replaced`] with the clock given: `passed` says whether the deadline passed.
fn replaced_with(content: &[u8], old: &[u8], new: &[u8], all: bool, passed: &mut dyn FnMut() -> bool) -> Result<Option<Vec<u8>>, String> {
    if old.is_empty() {
        return Ok(None);
    }
    let mut scan = Scan::new(content, old);
    let mut out = Vec::new();
    let (mut from, mut done) = (0, false);
    while let Some(at) = scan.next(passed)? {
        out.extend_from_slice(&content[from..at]);
        out.extend_from_slice(new);
        if out.len() as u64 > MAX_BYTES {
            return Err(UNREADABLE.into());
        }
        from = at + old.len();
        done = true;
        if !all {
            break;
        }
    }
    if !done {
        return Ok(None);
    }
    out.extend_from_slice(&content[from..]);
    Ok(Some(out))
}

/// The content of the target now (L§6.3 `C`) and whether the file exists; the error is the reason of L§6.4 step 8.
fn present(target: &Path) -> Result<(Vec<u8>, bool), &'static str> {
    let bytes = match sys::read_file(target, MAX_BYTES) {
        Ok(bytes) => bytes,
        Err(std::io::ErrorKind::NotFound) => return Ok((Vec::new(), false)),
        Err(_) => return Err(UNREADABLE),
    };
    if bytes.len() as u64 > MAX_BYTES {
        return Err(UNREADABLE);
    }
    Ok((bytes, true))
}

/// L§6.4 step 2: false for a target path that the guard and the client can read as two different files: an empty
/// path, white space at its start or end, a `~` at its start, a path separator at its end (the client follows a link
/// there), or a last component `.`.
fn plain_path(path: &str) -> bool {
    let separator = |c: char| c == '/' || c == std::path::MAIN_SEPARATOR;
    let (Some(first), Some(last)) = (path.chars().next(), path.chars().last()) else { return false };
    let dot = path == "." || path.strip_suffix('.').is_some_and(|rest| rest.ends_with(separator));
    !(first.is_whitespace() || last.is_whitespace() || first == '~' || separator(last) || dot)
}

/// L§6.4 steps 2 to 3b: the absolute target of the call, or the reason of its refusal. No git call.
fn checked_target(tool: &str, input: Option<&Value>, cwd: Option<&str>, own: &[PathBuf]) -> Result<PathBuf, String> {
    let notebook = tool.eq_ignore_ascii_case("NotebookEdit");
    let text = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str);
    // Step 2.
    let path = text(if notebook { "notebook_path" } else { "file_path" }).filter(|p| plain_path(p)).ok_or(INCOMPLETE)?;
    let target = match (Path::new(path).is_absolute(), cwd) {
        (true, _) => PathBuf::from(path),
        (false, Some(cwd)) if Path::new(cwd).is_absolute() => Path::new(cwd).join(path),
        _ => return Err(INCOMPLETE.into()),
    };
    // Step 3: before G1, so that a link outside a repository cannot point into one.
    if sys::kind(&target, false) == Ok(Kind::Link) {
        return Err(SYMLINK.into());
    }
    // A folder of the path that is a link to nothing: the client can make what the link names, in a repository or not.
    let dangling = |a: &Path| sys::kind(a, false) == Ok(Kind::Link) && sys::kind(a, true).is_err();
    if target.ancestors().skip(1).any(dangling) {
        return Err(SYMLINK.into());
    }
    // Step 3a: a `..` component (also a failure of G1 in `locate`; here it is before step 3b, which resolves the path).
    if target.components().any(|c| c == Component::ParentDir) {
        return Err(git_reason("rev-parse", RunError::Failed));
    }
    // Step 3b: before the "outside" permit. The limit and the role are read from files there.
    if own_data(&target, own) {
        return Err(OWN_DATA.into());
    }
    Ok(target)
}

/// The most symbolic links that [`followed`] follows for one path; more is a loop.
const MAX_LINKS: usize = 40;

/// L§6.12: the absolute `path` with each symbolic link followed, also a link to nothing, and each `..` applied to the
/// part before it, so the result is the file that the client writes. No file system call but `read_link`. None for a
/// relative path or after [`MAX_LINKS`] links.
fn followed(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let parts = |p: &Path| p.components().rev().map(|c| PathBuf::from(c.as_os_str())).collect::<Vec<_>>();
    let mut todo = parts(path);
    let mut done = PathBuf::new();
    let mut links = 0;
    while let Some(next) = todo.pop() {
        match next.components().next() {
            Some(Component::ParentDir) => {
                done.pop();
            }
            Some(Component::CurDir) | None => {}
            Some(Component::Normal(_)) => {
                done.push(&next);
                if let Some(link) = sys::read_link(&done) {
                    links += 1;
                    if links > MAX_LINKS {
                        return None;
                    }
                    done.pop();
                    if link.is_absolute() {
                        done = PathBuf::new();
                    }
                    todo.extend(parts(&link));
                }
            }
            Some(_) => done.push(&next),
        }
    }
    Some(done)
}

/// L§6.12: true when `target` is in zygo's own data as the client would write it: its literal path (when it has no
/// `..` component) or its [`followed`] path is one of `own` or below one, each root literal or resolved. A path that
/// does not resolve is compared literally only.
fn own_data_outside_run(target: &Path, own: &[PathBuf]) -> bool {
    let literal = (!target.components().any(|c| c == Component::ParentDir)).then(|| target.to_path_buf());
    let targets: Vec<PathBuf> = literal.into_iter().chain(followed(target)).collect();
    let roots: Vec<PathBuf> = own.iter().flat_map(|root| std::iter::once(root.clone()).chain(resolved(root))).collect();
    targets.iter().any(|t| roots.iter().any(|root| t.starts_with(root)))
}

/// L§6.12: the decision for one lead call outside an execute run. The call passes unless its path resolves into
/// zygo's own data (L§6.4 step 3b): then the result is `NoCount` with [`OWN_DATA`]. A path that steps 2 to 3a refuse
/// (an input that is not complete, a symbolic link, a `..` component) is resolved and tested too; a path that is
/// missing or does not resolve passes. `own` is as for [`decide`]. No git call.
pub fn decide_outside_run(tool: &str, input: Option<&Value>, cwd: Option<&str>, own: &[PathBuf]) -> Decision {
    let key = if tool.eq_ignore_ascii_case("NotebookEdit") { "notebook_path" } else { "file_path" };
    let Some(path) = input.and_then(|i| i.get(key)).and_then(Value::as_str) else { return Decision::Permit };
    let absolute = |p: &str| match (Path::new(p).is_absolute(), cwd) {
        (true, _) => Some(PathBuf::from(p)),
        (false, Some(cwd)) if Path::new(cwd).is_absolute() && !p.is_empty() => Some(Path::new(cwd).join(p)),
        _ => None,
    };
    let own_target = [path, path.trim()].into_iter().filter_map(absolute).any(|t| own_data_outside_run(&t, own));
    if own_target {
        Decision::NoCount(OWN_DATA.into())
    } else {
        Decision::Permit
    }
}

/// L§6.4 steps 2 to 13 for one lead call. `tool` is `Edit`, `Write` or `NotebookEdit` (compared without case);
/// `input` is the tool input; `cwd` is the `cwd` of the hook input, for a relative target; `limit` has no 0 (step 1
/// is the caller's); `own` holds the folders and files of zygo's own data (step 3b); `session_dir` is the session
/// directory, which can hold `lead-edit-base.json` (L§6.11), and None is "no base". The call is not applied.
pub fn decide(
    tool: &str,
    input: Option<&Value>,
    cwd: Option<&str>,
    limit: Limit,
    own: &[PathBuf],
    session_dir: Option<&Path>,
    deadline: Instant,
) -> Decision {
    decide_in(tool, input, cwd, limit, own, session_dir, deadline).unwrap_or_else(Decision::NoCount)
}

fn decide_in(
    tool: &str,
    input: Option<&Value>,
    cwd: Option<&str>,
    limit: Limit,
    own: &[PathBuf],
    session_dir: Option<&Path>,
    deadline: Instant,
) -> Result<Decision, String> {
    let notebook = tool.eq_ignore_ascii_case("NotebookEdit");
    let exempt = !session_dir.is_some_and(exemption_broken);
    let write = tool.eq_ignore_ascii_case("Write");
    let text = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str);
    let target = checked_target(tool, input, cwd, own)?;
    // Steps 4 and 5.
    let place = match locate(&target, deadline)? {
        Found::Outside => return Ok(Decision::Permit),
        Found::In(place) => place,
    };
    // Step 6.
    // A notebook has no measure: a planning notebook is permitted (step 9a), any other is refused. No step 7 to 9.
    if notebook {
        if exempt && planning(place.rel.as_bytes()) && sole_link(&place.top.join(&place.rel)) {
            return Ok(Decision::Permit);
        }
        return Err(NO_MEASURE.into());
    }
    // Step 7.
    let call = if write {
        (text("content").ok_or(INCOMPLETE)?, None)
    } else {
        (text("new_string").ok_or(INCOMPLETE)?, Some(text("old_string").ok_or(INCOMPLETE)?))
    };
    // Step 8, and the size of the call (L§6.3).
    let (before, exists) = present(&target)?;
    let (size, changes) = match call {
        (content, None) => {
            if content.len() as u64 > MAX_BYTES {
                return Err(UNREADABLE.into());
            }
            (changed_lines(&before, content.as_bytes()), !exists || before != content.as_bytes())
        }
        (new, Some(old)) => {
            let all = input.and_then(|i| i.get("replace_all")).and_then(Value::as_bool).unwrap_or(false);
            match replaced(&before, old.as_bytes(), new.as_bytes(), all, deadline)? {
                Some(after) if after.len() as u64 > MAX_BYTES => return Err(UNREADABLE.into()),
                Some(after) => (changed_lines(&before, &after), !exists || before != after),
                None if all => return Err(NOT_COMPUTED.into()),
                // The client can refuse the call or apply it by a rule of its own: the size of the input counts.
                None => (lines(old.as_bytes()) + lines(new.as_bytes()), true),
            }
        }
    };
    // Step 9.
    if ignored(&place, deadline)? {
        return Err(IGNORED.into());
    }
    // Step 9a: a planning file is permitted. `place.rel` is below the canonical top, as the count sees it. A target that
    // is a regular file with more than one link is also another path: it is counted.
    if exempt && planning(place.rel.as_bytes()) && sole_link(&place.top.join(&place.rel)) {
        return Ok(Decision::Permit);
    }
    // Step 10.
    let tree = tree(&place.top, deadline)?;
    // L§6.11: the base of the checkout, when its entry has the `HEAD` of now. No entry: no git call.
    let base = match session_dir.and_then(|d| read_base(d, &place.top)) {
        Some(base) if head(&place.top, deadline)? == base.head => base,
        _ => Base { head: String::new(), lines: 0, files: 0 },
    };
    // Step 11: no read of a new file for this result.
    let files = tree.files().saturating_sub(base.files) + u64::from(changes && !tree.holds(&place.rel));
    if files > u64::from(limit.files) {
        return Ok(Decision::OverFiles { files, limit: limit.files });
    }
    // Step 12.
    let lines = tree.lines(&place.top, deadline)?.saturating_sub(base.lines) + size;
    if lines > u64::from(limit.lines) {
        return Ok(Decision::OverLines { lines, limit: limit.lines });
    }
    Ok(Decision::Permit)
}

/// L§6.11: the count of the checkout that holds `cwd` (the reset of `/zygo:lead-edit reset`): its canonical top
/// directory and its base. `Ok(None)` when `cwd` is in no git work tree; `Err` with the reason of the call that failed.
pub fn checkout_count(cwd: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String> {
    let dir = sys::canonical(cwd).map_err(|_| git_reason("rev-parse", RunError::Failed))?;
    let Some(top) = top_of(&dir, deadline)? else { return Ok(None) };
    let tree = tree(&top, deadline)?;
    let (lines, files) = (tree.lines(&top, deadline)?, tree.files());
    let head = head(&top, deadline)?;
    Ok(Some((top, Base { head, lines, files })))
}
