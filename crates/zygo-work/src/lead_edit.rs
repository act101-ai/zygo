//! Lead quick edit (`docs/specs/2026-11-30-lead-quick-edit-design.md`, `L§n`): the line measure, the count of a
//! checkout against its `HEAD` (L§6.2), the size of one edit call (L§6.3) and the decision (L§6.4 steps 2 to 13).
//! Nothing here changes a file, the index or a git object (L-C2).

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::repo::{git_cmd, run_bounded_err, run_bounded_out, Ran, RunError};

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
/// The replacement loop of an `Edit` checks the deadline each time it has done this many replacements.
const DEADLINE_STEP: usize = 4096;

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
fn guard_git(dir: &Path, args: &[&str]) -> Command {
    let mut c = git_cmd(OsStr::new("git"), dir, args);
    c.env_remove("GIT_CEILING_DIRECTORIES");
    c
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
    let out = match run_bounded_err(g1(&dir), deadline) {
        Ok(out) => String::from_utf8(out).map_err(|_| failed())?,
        Err((RunError::Failed, err)) if outside(&err) => return Ok(Found::Outside),
        Err((e, _)) => return Err(git_reason("rev-parse", e)),
    };
    let top = out.lines().next().filter(|l| !l.is_empty()).ok_or_else(failed)?;
    let top = zygo_core::paths::canonical(Path::new(top)).map_err(|_| failed())?;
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

/// G2 (L§6.2): true when git ignores `rel`. Exit 0 is "ignored", exit 1 is "not ignored"; each other exit is a failure.
fn ignored(place: &Place, deadline: Instant) -> Result<bool, String> {
    let ran = run(&place.top, "check-ignore", &["check-ignore", "-q", "--", &place.rel], deadline)?;
    match ran.code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(git_reason("check-ignore", RunError::Failed)),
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
    let new = others.out.split(|b| *b == 0).filter(|e| !e.is_empty() && !e.ends_with(b"/")).map(<[u8]>::to_vec).collect();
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

/// The positions of the occurrences of `needle` (not empty) in `hay` that do not overlap, in order. The search is one
/// pass: the two texts are checked as UTF-8 one time, and each byte of `hay` is searched one time.
fn occurrences<'a>(hay: &'a [u8], needle: &'a [u8]) -> Box<dyn Iterator<Item = usize> + 'a> {
    if let (Ok(h), Ok(n)) = (std::str::from_utf8(hay), std::str::from_utf8(needle)) {
        return Box::new(h.match_indices(n).map(|(at, _)| at));
    }
    let mut from = 0;
    Box::new(std::iter::from_fn(move || {
        let at = from + hay.get(from..)?.windows(needle.len()).position(|w| w == needle)?;
        from = at + needle.len();
        Some(at)
    }))
}

/// `content` with the first occurrence of `old` replaced by `new`, or each occurrence when `all`; none when `old` is
/// empty or is not in `content`. The errors: [`TIMED_OUT`] when the deadline passes in the loop (checked at each
/// 4096th replacement), and [`UNREADABLE`] as soon as the result is larger than [`MAX_BYTES`].
fn replaced(content: &[u8], old: &[u8], new: &[u8], all: bool, deadline: Instant) -> Result<Option<Vec<u8>>, String> {
    if old.is_empty() {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(content.len());
    let (mut from, mut done) = (0, 0usize);
    for at in occurrences(content, old) {
        if done.is_multiple_of(DEADLINE_STEP) && Instant::now() >= deadline {
            return Err(TIMED_OUT.into());
        }
        out.extend_from_slice(&content[from..at]);
        out.extend_from_slice(new);
        if out.len() as u64 > MAX_BYTES {
            return Err(UNREADABLE.into());
        }
        from = at + old.len();
        done += 1;
        if !all {
            break;
        }
    }
    if done == 0 {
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

/// L§6.4 steps 2 to 13 for one lead call. `tool` is `Edit`, `Write` or `NotebookEdit` (compared without case);
/// `input` is the tool input; `cwd` is the `cwd` of the hook input, for a relative target; `limit` has no 0 (step 1
/// is the caller's); `own` holds the folders and files of zygo's own data (step 3b). The call is not applied.
pub fn decide(tool: &str, input: Option<&Value>, cwd: Option<&str>, limit: Limit, own: &[PathBuf], deadline: Instant) -> Decision {
    decide_in(tool, input, cwd, limit, own, deadline).unwrap_or_else(Decision::NoCount)
}

fn decide_in(tool: &str, input: Option<&Value>, cwd: Option<&str>, limit: Limit, own: &[PathBuf], deadline: Instant) -> Result<Decision, String> {
    let notebook = tool.eq_ignore_ascii_case("NotebookEdit");
    let write = tool.eq_ignore_ascii_case("Write");
    let text = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str);
    // Step 2.
    let path = text(if notebook { "notebook_path" } else { "file_path" }).filter(|p| !p.is_empty()).ok_or(INCOMPLETE)?;
    let target = match (Path::new(path).is_absolute(), cwd) {
        (true, _) => PathBuf::from(path),
        (false, Some(cwd)) if Path::new(cwd).is_absolute() => Path::new(cwd).join(path),
        _ => return Err(INCOMPLETE.into()),
    };
    // Step 3: before G1, so that a link outside a repository cannot point into one.
    if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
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
    // Steps 4 and 5.
    let place = match locate(&target, deadline)? {
        Found::Outside => return Ok(Decision::Permit),
        Found::In(place) => place,
    };
    // Step 6.
    if notebook {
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
    // Step 10.
    let tree = tree(&place.top, deadline)?;
    // Step 11: no read of a new file for this result.
    let files = tree.files() + u64::from(changes && !tree.holds(&place.rel));
    if files > u64::from(limit.files) {
        return Ok(Decision::OverFiles { files, limit: limit.files });
    }
    // Step 12.
    let lines = tree.lines(&place.top, deadline)? + size;
    if lines > u64::from(limit.lines) {
        return Ok(Decision::OverLines { lines, limit: limit.lines });
    }
    Ok(Decision::Permit)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn replaced_checks_the_deadline_in_the_loop() {
        let content = "a\n".repeat(3 * DEADLINE_STEP);
        // A passed deadline stops the loop at its first check.
        assert_eq!(replaced(content.as_bytes(), b"a", b"b", true, Instant::now()), Err(TIMED_OUT.to_string()));
        assert_eq!(replaced(content.as_bytes(), b"a", b"b", true, far()), Ok(Some("b\n".repeat(3 * DEADLINE_STEP).into_bytes())));
        // No occurrence: no replacement, so no check.
        assert_eq!(replaced(content.as_bytes(), b"x", b"b", true, Instant::now()), Ok(None));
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
