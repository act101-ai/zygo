//! Lead quick edit for the verb `lead-edit` (`docs/specs/2026-11-30-lead-quick-edit-design.md`, `L§n`; PH-24): the
//! line measure, the count of a checkout against its `HEAD` (L§6.2) and its base file (L§6.11). The code of
//! `crates/zygo-work/src/lead_edit.rs`; the core keeps that file for its callers in process. In the component git runs
//! through `git-ext` ([`crate::sys`]).

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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

pub const UNREADABLE: &str = "the file cannot be read";
/// L§6.2: a G3 row with no numbers for a file that is not binary by zygo's own test.
pub const NO_LINE_COUNT: &str = "git gives no line count for a text file";
/// The deadline passed in work that is not a git call: the read of the new files, or the replacement of an `Edit`.
pub const TIMED_OUT: &str = "timed out";
/// L§6.2: the one git message that means "the target is in no git work tree" (under `LC_ALL=C`).
const NOT_A_REPOSITORY: &str = "not a git repository (or any";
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

/// The whole stdout and the exit of one git call of G2 to G4 (`zygo_work::repo::Ran`).
struct Ran {
    ok: bool,
    out: Vec<u8>,
}

/// One git call of G2 to G4 through the pinned runner (L-C2): the whole stdout and the exit status.
fn run(top: &Path, call: &str, args: &[&str], deadline: Instant) -> Result<Ran, String> {
    let r = ran(&guard_git(top, args), deadline).map_err(|e| git_reason(call, e))?;
    Ok(Ran { ok: r.success(), out: r.out })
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

/// L§5: the planning folders. A lead edit below one is permitted and is not counted (operator, 2026-12-08).
const PLANNING: [&str; 2] = ["docs/work", "docs/specs"];

/// True when `rel` (a path below the checkout top, `/` between components) is below one of [`PLANNING`], compared by
/// component: `docs/workshop/x.md` is not.
fn planning(rel: &[u8]) -> bool {
    let parts: Vec<&[u8]> = rel.split(|b| *b == b'/').collect();
    parts.len() > 2 && PLANNING.iter().any(|dir| dir.split('/').zip(&parts).all(|(a, b)| a.as_bytes() == *b))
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
