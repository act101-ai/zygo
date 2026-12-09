//! The plan reader (status-line-design SL§6.6): one bounded read of a work graph,
//! `<root>/docs/work/<program>/graph.md` and `history.md`, and its derived values.
//!
//! The row rules follow `work_graph.py` of the act-lite `work-graph` skill (cited as
//! `WG:<line>`). Only the rules that the derived values need apply: no full check
//! of `WG:422-511` (SL§8). Each defect of SL§6.6 gives `None`. The module writes
//! nothing to the terminal.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The time for one status line read of the plan (SL§6.6 "Bounds").
pub const BUDGET: Duration = Duration::from_millis(200);

/// The largest `graph.md` or `history.md` that is read (SL§6.6 "Bounds").
pub const MAX_FILE: u64 = 1 << 20;

/// The most folders of `docs/work` that rule 3 of SL-D10 reads (SL§6.6 "Bounds").
pub const MAX_PROGRAMS: usize = 64;

/// The derived values of one work graph (SL§6.6 "What is derived", SL-G4). Serialized, it is a fact of the plugin
/// `zygo-work` (the verb `plan` and the line 2 segments, PH-24).
#[derive(Clone, PartialEq, Debug, Default, serde::Serialize)]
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

pub use zygo_core::statusline::program_name;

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

/// The clock of the `until` checks: `Instant::now`, or a test clock.
type Clock<'a> = &'a dyn Fn() -> Instant;

/// The folder of the work graphs that is read first, below the repository root.
const WORK_DIR: &str = "docs/work";

/// The marker that a `graph.md` must hold (as the `work-graph` source, `sources.rs`).
const MARKER: &str = "<!-- work-graph -->";

/// The header of the node table (`WG:39`) and its older alias with `Tier` (`WG:42`).
const NODE_HEADER: [&str; 6] = ["ID", "Node", "Depends", "State", "Capability", "Refs"];
const TIER_HEADER: [&str; 6] = ["ID", "Node", "Depends", "State", "Tier", "Refs"];

/// `ID_RE` of `WG:34`.
fn id_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^[A-Z]+-?\d+$").expect("valid regex"))
}

/// `STATE_RE` of `WG:36`.
fn state_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^(TODO|PLANNED|IN-PROGRESS|DONE|BLOCKED\(.+\)|DROPPED\(.+\))$").expect("valid regex"))
}

/// The cells of a table row, as `split_cells` of `WG:113-145`: a `|` inside a code span
/// (a backtick run, closed by a run of the same length) or escaped as `\|` is text.
fn split_cells(line: &str) -> Vec<String> {
    let mut body = line.trim();
    if let Some(rest) = body.strip_prefix('|') {
        body = rest;
    }
    if body.ends_with('|') && !body.ends_with("\\|") {
        body = &body[..body.len() - 1];
    }
    let chars: Vec<char> = body.chars().collect();
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut fence = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && chars.get(i + 1) == Some(&'|') {
            current.push_str("\\|");
            i += 2;
            continue;
        }
        if ch == '`' {
            let run = chars[i..].iter().take_while(|c| **c == '`').count();
            if fence == 0 {
                fence = run;
            } else if run == fence {
                fence = 0;
            }
            current.extend(std::iter::repeat_n('`', run));
            i += run;
            continue;
        }
        if ch == '|' && fence == 0 {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
        i += 1;
    }
    cells.push(current.trim().to_string());
    cells
}

/// `is_separator` of `WG:165-166`.
fn is_separator(line: &str) -> bool {
    line.replace('|', "").trim().chars().all(|c| matches!(c, '-' | ':' | ' '))
}

/// The cells of each data row of a node table under `## Nodes`, as `table_rows` of `WG:193-217`.
fn table_rows(text: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let (mut in_section, mut in_table) = (false, false);
    for raw in text.lines() {
        let line = raw.trim_end();
        if let Some(rest) = line.strip_prefix("## ") {
            in_section = rest.trim() == "Nodes";
            in_table = false;
            continue;
        }
        if !in_section {
            continue;
        }
        if !line.starts_with('|') {
            in_table = false;
            continue;
        }
        let cells = split_cells(line);
        if cells == NODE_HEADER || cells == TIER_HEADER {
            in_table = true;
            continue;
        }
        if in_table && !is_separator(line) {
            out.push(cells);
        }
    }
    out
}

/// One node row: id, dependencies, state.
struct Row {
    id: String,
    depends: Vec<String>,
    state: String,
}

/// The node rows of one file (`parse_rows`, `WG:220-229`, and the state rule of `WG:447`);
/// `None` for a row that does not have six cells, an id that does not match `ID_RE`, or a
/// state that does not match `STATE_RE` (SL§6.6 "A malformed graph shows nothing").
fn parse_rows(text: &str) -> Option<Vec<Row>> {
    table_rows(text)
        .into_iter()
        .map(|cells| {
            if cells.len() != NODE_HEADER.len() || !id_re().is_match(&cells[0]) || !state_re().is_match(&cells[3]) {
                return None;
            }
            let depends =
                if cells[2] == "—" || cells[2].is_empty() { Vec::new() } else { cells[2].split(',').map(|d| d.trim().to_string()).collect() };
            Some(Row { id: cells[0].clone(), depends, state: cells[3].clone() })
        })
        .collect()
}

/// The text of the file at `path`: a regular file of at most `MAX_FILE` bytes, valid UTF-8.
fn read_text(path: &Path) -> Option<String> {
    String::from_utf8(read_capped(path, MAX_FILE)?).ok()
}

/// The node rows of `graph.md` and of `history.md` of the program folder `dir` (any folder that holds a `graph.md`);
/// `None` for each malformed case of SL§6.6 or `until` past.
fn read_rows_in(dir: &Path, until: Instant, now: Clock) -> Option<(Vec<Row>, Vec<Row>)> {
    if now() >= until {
        return None;
    }
    let graph = read_text(&dir.join("graph.md"))?;
    if !graph.contains(MARKER) {
        return None;
    }
    let graph = parse_rows(&graph)?;
    if graph.is_empty() || now() >= until {
        return None;
    }
    let path = dir.join("history.md");
    let history = match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        _ => parse_rows(&read_text(&path)?)?,
    };
    if now() >= until {
        return None;
    }
    let mut seen = HashSet::new();
    if !graph.iter().chain(&history).all(|r| seen.insert(r.id.as_str())) {
        return None;
    }
    Some((graph, history))
}

/// True when a row of `graph.md` is open: `TODO`, `PLANNED`, `IN-PROGRESS` or `BLOCKED(…)`.
fn is_open(r: &Row) -> bool {
    matches!(r.state.as_str(), "TODO" | "PLANNED" | "IN-PROGRESS") || r.state.starts_with("BLOCKED(")
}

/// The derived values of SL§6.6 "What is derived" from the rows of both files.
fn derive(program: &str, graph: &[Row], history: &[Row]) -> Plan {
    let all = || graph.iter().chain(history);
    let done: HashSet<&str> = all().filter(|r| r.state == "DONE").map(|r| r.id.as_str()).collect();
    let ids = |f: &dyn Fn(&Row) -> bool| graph.iter().filter(|r| f(r)).map(|r| r.id.clone()).collect::<Vec<_>>();
    let count = |f: &dyn Fn(&Row) -> bool| all().filter(|r| f(r)).fold(0u32, |n, _| n.saturating_add(1));
    Plan {
        program: program.to_string(),
        total: count(&|r| !r.state.starts_with("DROPPED(")),
        done: count(&|r| r.state == "DONE"),
        running: ids(&|r| r.state == "IN-PROGRESS"),
        blocked: ids(&|r| r.state.starts_with("BLOCKED(")),
        ready: ids(&|r| matches!(r.state.as_str(), "TODO" | "PLANNED") && r.depends.iter().all(|d| done.contains(d.as_str()))),
    }
}

/// The plan of the program folder `rel` (a path below `root`, from [`graph_text`] or the scan): the display name is the
/// name of the folder. `None` for a path with a symbolic link or a non-folder on the way, or when `graph.md` is missing,
/// not a regular file, above `MAX_FILE`, not UTF-8, or malformed (no marker, no node row, a row that does not have six
/// cells, an id or a state that does not match `WG:34-36`, an id two times across the two files), and when `history.md`
/// exists and is not read or is malformed. A dependency that names no row is not done (SL-D14).
fn read_folder(root: &Path, rel: &Path, until: Instant, now: Clock) -> Option<Plan> {
    let name = rel.file_name()?.to_str().filter(|n| program_name(n))?;
    if !plain_folders(root, rel) {
        return None;
    }
    let (graph, history) = read_rows_in(&root.join(rel), until, now)?;
    Some(derive(name, &graph, &history))
}

/// True when each part of `rel` below `root` is a folder and not a symbolic link (`symlink_metadata`): the rule of the
/// scan ([`folders`]) for a path that a run record or a pick names.
fn plain_folders(root: &Path, rel: &Path) -> bool {
    let mut path = root.to_path_buf();
    rel.components().all(|c| {
        path.push(c);
        std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir())
    })
}

/// The program of a `ZYGO_WORK` value of the form `work-graph:<program>/<node>`
/// (SL-D10 rule 2): a program name and a non-empty node part; else `None`.
fn work_program(work: &str) -> Option<&str> {
    let (program, node) = work.strip_prefix("work-graph:")?.split_once('/')?;
    (program_name(program) && !node.is_empty()).then_some(program)
}

/// The folder below `dir` that holds a program: the names of its folder entries in name order (a symbolic link is
/// not a folder here); `None` when `until` is past.
fn folders(dir: &Path, until: Instant, now: Clock) -> Option<Vec<String>> {
    let mut names: Vec<std::ffi::OsString> = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return Some(Vec::new()) };
    for entry in entries {
        if now() >= until {
            return None;
        }
        let Ok(entry) = entry else { continue };
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            names.push(entry.file_name());
        }
    }
    names.sort_by(|a, b| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    Some(names.into_iter().take(MAX_PROGRAMS).filter_map(|n| n.into_string().ok()).collect())
}

/// The folders that can hold programs, below `root`: `docs/work` first, then each other `docs/<dir>` in name order.
fn graph_dirs(root: &Path, until: Instant, now: Clock) -> Option<Vec<PathBuf>> {
    let mut dirs = vec![PathBuf::from(WORK_DIR)];
    for name in folders(&root.join("docs"), until, now)? {
        let dir = Path::new("docs").join(name);
        if dir != Path::new(WORK_DIR) {
            dirs.push(dir);
        }
    }
    Some(dirs)
}

/// The program folders of `root` in scan order, at most `MAX_PROGRAMS` for all the folders of [`graph_dirs`]
/// (SL§6.6 "Bounds"): a name that is not a program name counts and is skipped later. `None` when `until` is past.
fn candidates(root: &Path, until: Instant, now: Clock) -> Option<Vec<PathBuf>> {
    let mut out = Vec::new();
    for dir in graph_dirs(root, until, now)? {
        for name in folders(&root.join(&dir), until, now)? {
            if out.len() >= MAX_PROGRAMS {
                return Some(out);
            }
            out.push(dir.join(name));
        }
    }
    Some(out)
}

/// The plan of the program `name`: in `docs/work`, else in the first other `docs/<dir>` that has it.
fn by_name(root: &Path, name: &str, until: Instant, now: Clock) -> Option<Plan> {
    if !program_name(name) {
        return None;
    }
    if let Some(plan) = read_folder(root, &Path::new(WORK_DIR).join(name), until, now) {
        return Some(plan);
    }
    for dir in graph_dirs(root, until, now)?.into_iter().skip(1) {
        if let Some(plan) = read_folder(root, &dir.join(name), until, now) {
            return Some(plan);
        }
    }
    None
}

/// The one rule of the graph path of the run record (SL-D10 rule 3), for the prompt hook that writes it and the plan
/// reader that reads it: a bare program name, or `docs/<dir>/<program>` with an optional `/graph.md`, each part a
/// [`program_name`], `.` parts dropped (no `..`, no root). The normal form, else `None`. Text only: [`read_folder`]
/// checks the folders on disk.
pub fn graph_text(graph: &str) -> Option<String> {
    use std::path::Component;
    let mut parts: Vec<&str> = Vec::new();
    for c in Path::new(graph).components() {
        match c {
            Component::Normal(n) => parts.push(n.to_str().filter(|n| program_name(n))?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    let ok = match parts[..] {
        [name] => name != "graph.md",
        ["docs", _, _] => true,
        ["docs", _, _, "graph.md"] => true,
        _ => false,
    };
    ok.then(|| parts.join("/"))
}

/// The plan of the run record's `graph` (rule 3): a bare program name is looked up as a name; any other value is a
/// `docs/<dir>/<program>` folder or its `graph.md` (see [`graph_text`]).
fn run_plan(root: &Path, graph: &str, until: Instant, now: Clock) -> Option<Plan> {
    let text = graph_text(graph)?;
    if !text.contains('/') {
        return by_name(root, &text, until, now);
    }
    let folder: PathBuf = text.split('/').take(3).collect();
    read_folder(root, &folder, until, now)
}

/// The outcome of rule 5 and 6 of SL-D10: the one open program of the scan, or the number of open programs.
fn open_programs(root: &Path, until: Instant, now: Clock) -> Outcome {
    let mut found: Vec<Plan> = Vec::new();
    let Some(folders) = candidates(root, until, now) else { return Outcome::None };
    for rel in folders {
        let Some(name) = rel.file_name().and_then(|n| n.to_str()).filter(|n| program_name(n)) else { continue };
        let Some((graph, history)) = read_rows_in(&root.join(&rel), until, now) else {
            if now() >= until {
                return Outcome::None;
            }
            continue;
        };
        if graph.iter().any(is_open) {
            found.push(derive(name, &graph, &history));
        }
    }
    if now() >= until {
        return Outcome::None;
    }
    match found.len() {
        0 => Outcome::None,
        1 => Outcome::Plan(found.remove(0)),
        n => Outcome::Ambiguous(n),
    }
}

/// The program names and paths that rules 1 to 4 of SL-D10 use.
#[derive(Clone, Copy, Debug, Default)]
pub struct Picks<'a> {
    /// Rule 1: the program of the stored plan report.
    pub reported: Option<&'a str>,
    /// Rule 2: the program of the session or config pick (`zygo statusline program`, SL§6.5).
    pub picked: Option<&'a str>,
    /// Rule 3: the graph of the execute run record: a path relative to the root (`graph.md` or its folder), or a bare
    /// program name.
    pub run_graph: Option<&'a str>,
    /// Rule 4: the value of `ZYGO_WORK`, used only in the form `work-graph:<program>/<node>`.
    pub work: Option<&'a str>,
}

/// The result of [`select`].
#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    /// A plan: line 2 shows it.
    Plan(Plan),
    /// Two or more programs are open and no rule chose one: the number of open programs.
    Ambiguous(usize),
    /// No plan, or `until` past.
    None,
}

/// The plan for the status line by the rules of SL-D10, in order: 1 the program that the agent reported; 2 the pick
/// of the session or config; 3 the graph of the execute run record; 4 the program of `ZYGO_WORK` (form
/// `work-graph:<program>/<node>`); 5 the one program of the scan (`docs/work` first, then each other `docs/<dir>`,
/// at most `MAX_PROGRAMS` folders in all) whose `graph.md` has an open row (`TODO`, `PLANNED`, `IN-PROGRESS`,
/// `BLOCKED(…)`); 6 with two or more open programs, `Ambiguous`. A rule whose program gives no plan passes to the next.
/// `None` when `until` is past at any check. Writes nothing.
pub fn select(root: &Path, picks: &Picks, until: Instant) -> Outcome {
    select_with(root, picks, until, &Instant::now)
}

/// [`select`] on each of `roots` in turn, with the one `until` for all of them: the first root whose outcome is a
/// `Plan` or `Ambiguous` wins; `None` when no root gives either (SL§6.6 "Where").
pub fn select_in(roots: &[&Path], picks: &Picks, until: Instant) -> Outcome {
    for root in roots {
        match select(root, picks, until) {
            Outcome::None => {}
            found => return found,
        }
    }
    Outcome::None
}

/// The plan roots of a checkout (SL§6.6 "Where"): its own top folder first, then the main worktree when that is
/// another folder. `top` None (a cached git part of an older zygo) gives the main root only. With no main root (a
/// bare repository) there is no root, whatever `top` is.
pub fn roots_of(top: Option<&Path>, main_root: Option<&Path>) -> Vec<PathBuf> {
    let Some(main) = main_root else { return Vec::new() };
    let mut roots: Vec<PathBuf> = top.filter(|t| *t != main).map(Path::to_path_buf).into_iter().collect();
    roots.push(main.to_path_buf());
    roots
}

/// `select` with the clock `now` (the test seam of the `until` checks).
fn select_with(root: &Path, picks: &Picks, until: Instant, now: Clock) -> Outcome {
    let named = [picks.reported, picks.picked];
    for name in named.into_iter().flatten() {
        if let Some(plan) = by_name(root, name, until, now) {
            return Outcome::Plan(plan);
        }
    }
    if let Some(plan) = picks.run_graph.and_then(|g| run_plan(root, g, until, now)) {
        return Outcome::Plan(plan);
    }
    if let Some(plan) = picks.work.and_then(work_program).and_then(|p| by_name(root, p, until, now)) {
        return Outcome::Plan(plan);
    }
    if now() >= until {
        return Outcome::None;
    }
    open_programs(root, until, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// The header and separator of a node table (`WG:39`).
    const TABLE: &str = "| ID | Node | Depends | State | Capability | Refs |\n|----|------|---------|-------|------------|------|\n";

    /// A root with a minimal valid program `fx`: in `graph.md` one open row `F-1` that
    /// depends on `H-1`; in `history.md` the `DONE` row `H-1`.
    fn fixture_root() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().expect("temp folder");
        let dir = tmp.path().join("docs/work/fx");
        std::fs::create_dir_all(&dir).expect("program folder");
        let graph = format!("# fx\n\n{MARKER}\n\n## Nodes\n\n{TABLE}| F-1 | Open | H-1 | TODO | implementation | — |\n");
        let history = format!("# fx — History\n\n## Nodes\n\n{TABLE}| H-1 | Done | — | DONE | implementation | — |\n");
        std::fs::write(dir.join("graph.md"), graph).expect("graph.md");
        std::fs::write(dir.join("history.md"), history).expect("history.md");
        tmp
    }

    /// Runs `f` with a clock that is before `until` for its first `k` calls and at `until`
    /// from then on; gives the result and the number of clock calls. No sleep, no timing.
    fn with_clock(k: usize, f: impl Fn(Instant, Clock) -> Option<Plan>) -> (Option<Plan>, usize) {
        let start = Instant::now();
        let until = start + Duration::from_secs(3600);
        let calls = Cell::new(0usize);
        let clock = || {
            let n = calls.get();
            calls.set(n + 1);
            if n < k {
                start
            } else {
                until
            }
        };
        let out = f(until, &clock);
        (out, calls.get())
    }

    /// L4 (review round 1): `until` is checked at entry, after `graph.md` and after
    /// `history.md`; an `until` that passes at any one of these checks gives no plan (SL§6.6).
    #[test]
    fn planread_until_passes_during_read() {
        let root = fixture_root();
        let read = |until: Instant, now: Clock| by_name(root.path(), "fx", until, now);
        let (plan, calls) = with_clock(usize::MAX, read);
        // total 2 and ready F-1: history.md was read (F-1 depends on the history row H-1).
        assert_eq!(plan.map(|p| (p.total, p.ready)), Some((2, vec!["F-1".to_string()])));
        assert_eq!(calls, 3, "checks: entry, after graph.md, after history.md");
        for k in 0..calls {
            assert_eq!(with_clock(k, read).0, None, "until passes at check {k}");
        }
    }

    /// L4: an `until` that passes at any check of `select` (each rule of SL-D10) gives no plan.
    #[test]
    fn planread_until_passes_during_select() {
        let root = fixture_root();
        let rules = [
            Picks { reported: Some("fx"), ..Picks::default() },
            Picks { picked: Some("fx"), ..Picks::default() },
            Picks { run_graph: Some("docs/work/fx/graph.md"), ..Picks::default() },
            Picks { work: Some("work-graph:fx/F-1"), ..Picks::default() },
            Picks::default(),
        ];
        for picks in rules {
            let select = |until: Instant, now: Clock| match select_with(root.path(), &picks, until, now) {
                Outcome::Plan(p) => Some(p),
                _ => None,
            };
            let (plan, calls) = with_clock(usize::MAX, select);
            assert_eq!(plan.map(|p| p.program), Some("fx".to_string()), "{picks:?}");
            for k in 0..calls {
                assert_eq!(with_clock(k, select).0, None, "{picks:?}: until passes at check {k}");
            }
        }
    }
}
