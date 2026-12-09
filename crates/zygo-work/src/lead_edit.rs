//! Lead quick edit (`docs/specs/2026-11-30-lead-quick-edit-design.md`, `L§n`): the line measure, the count of a
//! checkout against its `HEAD` (L§6.2), the size of one edit call (L§6.3) and the decision (L§6.4 steps 2 to 13).
//! Nothing here changes a file of a checkout, the index or a git object (L-C2). [`write_base`] is the one function here
//! that writes a file (`lead-edit-base.json` in the session directory, L§6.11); the guard does not call it.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::repo::{git_cmd, run_bounded_err, run_bounded_out, Checkout, Ran, RunError};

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

/// The bytes of the regular file `file`, at most [`BASE_MAX`]; None by the rules of [`base_map`].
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

/// L§6.11 "What a reset does" item 3: replaces the entry of `top` and keeps the other entries. A file that is absent,
/// is above the size bound or holds text that is not the object starts as no entries. The write is a new file and a
/// rename; a path that is not a regular file (a directory) can make the rename fail, and the error goes to the caller.
/// The guard does not call this.
pub fn write_base(session_dir: &Path, top: &Path, base: &Base) -> std::io::Result<()> {
    let key = top.to_str().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "the top directory is not UTF-8"))?;
    let file = session_dir.join(BASE_FILE);
    let mut map = base_map(&file).unwrap_or_default();
    map.insert(key.to_string(), base.clone());
    let bytes = serde_json::to_vec(&map).map_err(std::io::Error::other)?;
    zygo_core::session_dir::write_atomic(&file, &bytes).map_err(std::io::Error::other)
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
    path.ancestors().find_map(|a| Some(std::fs::canonicalize(a).ok()?.join(path.strip_prefix(a).ok()?)))
}

/// L§6.4 step 3b: true when `target` is one of `own` or is below one, with both sides resolved, so a link into a
/// folder of zygo's own data is found too. A target that does not resolve counts as zygo's own data (fail closed).
fn own_data(target: &Path, own: &[PathBuf]) -> bool {
    let Some(target) = resolved(target) else { return true };
    own.iter().filter_map(|root| resolved(root)).any(|root| target.starts_with(root))
}

/// A git call of the guard: the pinned runner (L-C2) without the caller's `GIT_CEILING_DIRECTORIES`. A ceiling stops
/// the repository discovery of git, so with it a target in a repository could read as "outside a repository".
///
/// It also runs without each `GIT_TRACE*` variable of the caller: a trace writes more lines to stderr, and the test of
/// "outside a repository" accepts one line only, so with a trace each target outside a repository would be refused.
fn guard_git(dir: &Path, args: &[&str]) -> Command {
    guard_git_env(dir, args, std::env::vars_os().map(|(k, _)| k))
}

/// [`guard_git`] with the names of the caller's environment variables given.
fn guard_git_env(dir: &Path, args: &[&str], names: impl Iterator<Item = std::ffi::OsString>) -> Command {
    let mut c = git_cmd(OsStr::new("git"), dir, args);
    c.env_remove("GIT_CEILING_DIRECTORIES");
    for name in names.filter(|n| n.to_str().is_some_and(|n| n.starts_with("GIT_TRACE"))) {
        c.env_remove(name);
    }
    c
}

/// True when `dir` or one of its ancestors has a `.git` entry, or an entry there that cannot be examined. git said
/// "not a git repository" for `dir`; with such an entry above the target that answer can come from a repository that
/// git cannot read (a `.git` folder with no permission), so it is not "outside a repository".
fn git_entry_above(dir: &Path) -> bool {
    dir.ancestors().any(|a| match std::fs::symlink_metadata(a.join(".git")) {
        Ok(_) => true,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    })
}

/// The command of G1 (L§6.2). `GIT_DISCOVERY_ACROSS_FILESYSTEM=1`: the discovery does not stop at a mount point, so a
/// mount point in a work tree is not "outside a repository".
fn g1(dir: &Path) -> Command {
    let mut c = guard_git(dir, &["rev-parse", "--path-format=absolute", "--show-toplevel"]);
    c.env("GIT_DISCOVERY_ACROSS_FILESYSTEM", "1");
    c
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
    let out = match run_bounded_err(g1(dir), deadline) {
        Ok(out) => String::from_utf8(out).map_err(|_| failed())?,
        Err((RunError::Failed, err)) if outside(&err) && !git_entry_above(dir) => return Ok(None),
        Err((RunError::Failed, _)) => return Err(failed()),
        Err((e, _)) => return Err(git_reason("rev-parse", e)),
    };
    let top = out.lines().next().filter(|l| !l.is_empty()).ok_or_else(failed)?;
    zygo_core::paths::canonical(Path::new(top)).map(Some).map_err(|_| failed())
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
    let dir = target.ancestors().skip(1).find(|d| d.is_dir()).ok_or(INCOMPLETE)?;
    let rest = target.strip_prefix(dir).map_err(|_| failed())?;
    let dir = zygo_core::paths::canonical(dir).map_err(|_| failed())?;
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

/// One git call of G2 to G4 through the pinned runner (L-C2): the whole stdout and the exit status.
fn run(top: &Path, call: &str, args: &[&str], deadline: Instant) -> Result<Ran, String> {
    run_bounded_out(guard_git(top, args), deadline, None).map_err(|e| git_reason(call, e))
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
/// not there yet is true. Where the system has no link count (not unix), the path alone decides.
fn sole_link(target: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(target).map_or(true, |m| m.nlink() == 1)
    }
    #[cfg(not(unix))]
    {
        let _ = target;
        true
    }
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
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(NO_LINE_COUNT.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(NO_LINE_COUNT.into()),
        Err(_) => return Err(UNREADABLE.into()),
    }
    let mut head = Vec::new();
    let file = std::fs::File::open(&path).map_err(|_| UNREADABLE)?;
    file.take(BINARY_HEAD as u64).read_to_end(&mut head).map_err(|_| UNREADABLE)?;
    if binary(&head) {
        Ok(())
    } else {
        Err(NO_LINE_COUNT.into())
    }
}

#[cfg(unix)]
fn rel_path(rel: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    Some(PathBuf::from(OsStr::from_bytes(rel)))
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
    let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let path = rel_path(rel).map(|r| top.join(r)).ok_or(UNREADABLE)?;
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if gone(&e) => return Ok(0),
        Err(_) => return Err(UNREADABLE.into()),
    };
    if meta.file_type().is_symlink() {
        return Ok(1);
    }
    if !meta.is_file() {
        return Ok(0);
    }
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if gone(&e) => return Ok(0),
        Err(_) => return Err(UNREADABLE.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?;
    Ok(if binary(&bytes) { 0 } else { lines(&bytes) })
}

/// The count of the checkout that holds `target` (L§6.2: G1, G3, G4), or "outside a repository". The error is the
/// reason of T3. The hook does not call it ([`decide`] is the entry point); it is public for the tests of the count.
#[doc(hidden)]
pub fn count(target: &Path, deadline: Instant) -> Result<Measured, String> {
    let place = match locate(target, deadline)? {
        Found::Outside => return Ok(Measured::Outside),
        Found::In(place) => place,
    };
    let tree = tree(&place.top, deadline)?;
    Ok(Measured::Inside(Count { lines: tree.lines(&place.top, deadline)?, files: tree.files() }))
}

/// L§6.11 "What a reset does" items 1 and 2: the checkout that holds the directory `cwd`: its canonical top directory,
/// the commit id of its `HEAD` and its count as the guard measures it (G1, G3, G4; no base is taken from it). None
/// when `cwd` is in no git work tree. The error is the reason of T3 (L§6.6).
pub fn checkout_count(cwd: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String> {
    let dir = zygo_core::paths::canonical(cwd).map_err(|_| git_reason("rev-parse", RunError::Failed))?;
    let Some(top) = top_of(&dir, deadline)? else { return Ok(None) };
    count_of(top, deadline).map(Some)
}

/// [`checkout_count`] for a checkout that is already found: its top directory and its deadline are used, so no
/// `rev-parse` call runs again. Never `Ok(None)`, as the checkout exists; the `Option` keeps the type of
/// [`checkout_count`].
pub fn checkout_count_at(co: &Checkout) -> Result<Option<(PathBuf, Base)>, String> {
    count_of(co.top.clone(), co.deadline).map(Some)
}

fn count_of(top: PathBuf, deadline: Instant) -> Result<(PathBuf, Base), String> {
    let tree = tree(&top, deadline)?;
    let (lines, files) = (tree.lines(&top, deadline)?, tree.files());
    let head = head(&top, deadline)?;
    Ok((top, Base { head, lines, files }))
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
    let meta = match std::fs::symlink_metadata(target) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), false)),
        Err(_) => return Err(UNREADABLE),
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(UNREADABLE);
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(target).map_err(|_| UNREADABLE)?;
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(|_| UNREADABLE)?;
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
    if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(SYMLINK.into());
    }
    // A folder of the path that is a link to nothing: the client can make what the link names, in a repository or not.
    let dangling = |a: &Path| std::fs::symlink_metadata(a).is_ok_and(|m| m.file_type().is_symlink()) && std::fs::metadata(a).is_err();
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
                if let Ok(link) = std::fs::read_link(&done) {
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
        if planning(place.rel.as_bytes()) && sole_link(&place.top.join(&place.rel)) {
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
    // Step 9a: a planning file is permitted. `place.rel` is below the canonical top, as the count sees it.
    // A target that is a regular file with more than one link is also another path (L§6.4): it is counted.
    if planning(place.rel.as_bytes()) && sole_link(&place.top.join(&place.rel)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn followed_applies_links_to_nothing_parent_components_and_stops_at_a_loop() {
        use std::os::unix::fs::symlink;
        let t = tempfile::TempDir::new().unwrap();
        let root = std::fs::canonicalize(t.path()).unwrap();
        std::fs::create_dir(root.join("own")).unwrap();
        // A relative link, a link to a folder that does not exist, and `..` after a link.
        symlink("own", root.join("rel")).unwrap();
        symlink(root.join("own").join("new"), root.join("dangling")).unwrap();
        assert_eq!(followed(&root.join("rel").join("x")), Some(root.join("own").join("x")));
        assert_eq!(followed(&root.join("dangling").join("x")), Some(root.join("own").join("new").join("x")));
        assert_eq!(followed(&root.join("rel").join("..").join("rel").join("y")), Some(root.join("own").join("y")));
        assert_eq!(followed(&root.join("none").join("..").join("own")), Some(root.join("own")));
        assert_eq!(followed(Path::new("relative")), None);
        symlink(root.join("b"), root.join("a")).unwrap();
        symlink(root.join("a"), root.join("b")).unwrap();
        assert_eq!(followed(&root.join("a")), None);
        // The own-data test outside a run: through the dangling link into `own`, and not for a sibling of `own`.
        let own = [root.join("own")];
        assert!(own_data_outside_run(&root.join("dangling").join("x"), &own));
        assert!(!own_data_outside_run(&root.join("own").join("..").join("other"), &own));
        assert!(!own_data_outside_run(&root.join("a"), &own));
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(3600)
    }

    fn env_of(c: &Command, key: &str) -> Option<Option<String>> {
        c.get_envs().find(|(k, _)| *k == OsStr::new(key)).map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
    }

    #[test]
    fn g1_crosses_mount_points_and_each_call_drops_the_ceiling() {
        // S3: a mount point in a work tree is not "outside". N2: a ceiling of the caller does not hide a repository.
        let c = g1(Path::new("."));
        assert_eq!(env_of(&c, "GIT_DISCOVERY_ACROSS_FILESYSTEM"), Some(Some("1".into())));
        assert_eq!(env_of(&c, "GIT_CEILING_DIRECTORIES"), Some(None), "removed on the child");
        assert_eq!(env_of(&c, "GIT_OPTIONAL_LOCKS"), Some(Some("0".into())));
        assert_eq!(env_of(&c, "LC_ALL"), Some(Some("C".into())));
        let other = guard_git(Path::new("."), &["ls-files"]);
        assert_eq!(env_of(&other, "GIT_CEILING_DIRECTORIES"), Some(None));
        assert_eq!(env_of(&other, "GIT_DISCOVERY_ACROSS_FILESYSTEM"), None);
    }

    #[test]
    fn outside_is_one_line_with_the_one_message() {
        assert!(outside(b"fatal: not a git repository (or any of the parent directories): .git\n"));
        assert!(outside(b"fatal: not a git repository (or any of the parent directories): .git\r\n"));
        // The other messages of `GIT_ABSENT` are not "outside".
        for other in
            ["fatal: ref HEAD is not a symbolic ref", "fatal: invalid object name 'x'", "fatal: this operation must be run in a work tree", ""]
        {
            assert!(!outside(other.as_bytes()), "{other}");
        }
        // A second line makes it a failure: a warning, or the mount-point pair.
        assert!(!outside(b"warning: ignoring broken ref x\nfatal: not a git repository (or any of the parent directories): .git\n"));
        assert!(!outside(
            b"fatal: not a git repository (or any parent up to mount point /mnt)\nStopping at filesystem boundary (GIT_DISCOVERY_ACROSS_FILESYSTEM not set).\n"
        ));
    }

    #[test]
    fn replaced_first_and_each_occurrence() {
        let r = |c: &[u8], o: &[u8], n: &[u8], all| replaced(c, o, n, all, far()).unwrap();
        assert_eq!(r(b"a b a b", b"a", b"X", false), Some(b"X b a b".to_vec()));
        assert_eq!(r(b"a b a b", b"a", b"X", true), Some(b"X b X b".to_vec()));
        assert_eq!(r(b"aaaa", b"aa", b"b", true), Some(b"bb".to_vec()), "occurrences do not overlap");
        assert_eq!(r(b"aaa", b"aa", b"b", true), Some(b"ba".to_vec()));
        assert_eq!(r(b"a b", b"c", b"X", true), None);
        assert_eq!(r(b"a b", b"", b"X", true), None);
        // A content that is not UTF-8 is searched as bytes.
        assert_eq!(r(b"\xff a \xff a", b"a", b"X", true), Some(b"\xff X \xff X".to_vec()));
        assert_eq!(r(b"\xff a \xff a", b"\xff", b"", false), Some(b" a \xff a".to_vec()));
        assert_eq!(r(b"\xff\xff\xff", b"\xff\xff", b"b", true), Some(b"b\xff".to_vec()));
    }

    /// `replaced_with` with a clock that says "passed" at its `at`-th question (never, for 0). Returns the result and
    /// the number of questions.
    fn clocked(content: &[u8], old: &[u8], all: bool, at: usize) -> (Result<Option<Vec<u8>>, String>, usize) {
        let mut asked = 0;
        let mut passed = || {
            asked += 1;
            asked == at
        };
        let got = replaced_with(content, old, b"b", all, &mut passed);
        (got, asked)
    }

    #[test]
    fn replaced_checks_the_deadline_in_the_scan() {
        // 200,000 bytes: the scan asks the clock at byte 0, 65536, 131072 and 196608.
        let content = "a\n".repeat(100_000);
        let done = Ok(Some("b\n".repeat(100_000).into_bytes()));
        assert_eq!(clocked(content.as_bytes(), b"a", true, 0), (done, 4));
        // The deadline passes after the first check: the scan stops at the check where the clock says so, with
        // replacements done before it. This proves the check inside the loop.
        for at in [1, 2, 3, 4] {
            assert_eq!(clocked(content.as_bytes(), b"a", true, at), (Err(TIMED_OUT.to_string()), at), "{at}");
        }
        // The same when the text is not found, and for a content that is not UTF-8.
        assert_eq!(clocked(content.as_bytes(), b"x", true, 0), (Ok(None), 4));
        assert_eq!(clocked(content.as_bytes(), b"x", true, 3), (Err(TIMED_OUT.to_string()), 3));
        let mut bytes = content.clone().into_bytes();
        bytes[0] = 0xFF;
        assert_eq!(clocked(&bytes, b"x", false, 0), (Ok(None), 4));
        assert_eq!(clocked(&bytes, b"x", false, 4), (Err(TIMED_OUT.to_string()), 4));
        // The first occurrence only: the scan stops at it, after one check.
        assert_eq!(clocked(content.as_bytes(), b"a", false, 0).1, 1);
        // The real clock: a passed deadline stops the scan at its first check, found or not.
        assert_eq!(replaced(content.as_bytes(), b"a", b"b", true, Instant::now()), Err(TIMED_OUT.to_string()));
        assert_eq!(replaced(content.as_bytes(), b"x", b"b", true, Instant::now()), Err(TIMED_OUT.to_string()));
        assert_eq!(replaced(b"", b"x", b"b", true, Instant::now()), Ok(None), "nothing to scan");
    }

    #[test]
    fn absent_long_text_is_one_pass_over_the_content() {
        // 8 MiB of `a` with one 0xFF byte; the text is 64 KiB of `a` and one `b`. Each position of the content starts
        // a match of the whole text but its last byte: a search that compares at each position does 2^39 steps. One
        // pass asks the clock one time for each 64 KiB: 128 questions.
        let mut content = vec![b'a'; MAX_BYTES as usize];
        content[MAX_BYTES as usize / 2] = 0xFF;
        let mut old = vec![b'a'; 64 * 1024];
        old.push(b'b');
        assert_eq!(clocked(&content, &old, true, 0), (Ok(None), 128));
        // All UTF-8: the same pass.
        let content = vec![b'a'; MAX_BYTES as usize];
        assert_eq!(clocked(&content, &old, false, 0), (Ok(None), 128));
    }

    #[test]
    fn guard_git_drops_the_trace_variables() {
        // N4: with `GIT_TRACE` on, git writes more stderr lines, and the one-line test of "outside" would fail.
        let keys = ["GIT_TRACE", "GIT_TRACE2_EVENT", "GIT_TRACE_SETUP", "GIT_TRAILER_X", "PATH", "git_trace"].map(std::ffi::OsString::from);
        let c = guard_git_env(Path::new("."), &["ls-files"], keys.into_iter());
        for removed in ["GIT_TRACE", "GIT_TRACE2_EVENT", "GIT_TRACE_SETUP", "GIT_CEILING_DIRECTORIES"] {
            assert_eq!(env_of(&c, removed), Some(None), "{removed}");
        }
        for kept in ["GIT_TRAILER_X", "PATH", "git_trace"] {
            assert_eq!(env_of(&c, kept), None, "{kept}");
        }
    }

    #[test]
    fn replaced_stops_when_the_result_passes_the_size_bound() {
        let content = "a".repeat(1024);
        let new = "b".repeat(MAX_BYTES as usize / 512);
        assert_eq!(replaced(content.as_bytes(), b"a", new.as_bytes(), true, far()), Err(UNREADABLE.to_string()));
    }

    #[test]
    fn new_file_reads_stop_at_the_deadline() {
        // N4: the reason is `timed out`, with no git call named, because no git call ran.
        let t = Tree { tracked: vec![(b"a".to_vec(), 3)], new: vec![b"n1".to_vec(), b"n2".to_vec()] };
        assert_eq!(t.lines(Path::new("."), Instant::now()), Err(TIMED_OUT.to_string()));
        // With no new file there is no read, and the lines of G3 are the result.
        let t = Tree { tracked: vec![(b"a".to_vec(), 3)], new: vec![] };
        assert_eq!(t.lines(Path::new("."), Instant::now()), Ok(3));
        // A new file that is not there now counts 0 lines.
        let dir = tempfile::tempdir().unwrap();
        let t = Tree { tracked: vec![(b"a".to_vec(), 3)], new: vec![b"gone".to_vec()] };
        assert_eq!(t.lines(dir.path(), far()), Ok(3));
    }
}
