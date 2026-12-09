//! SL-9: the plan reader (status-line-design SL§6.6, SL-D10, SL-D14; acceptance items 20 to 23a).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zygo_work::plan::{self, Outcome, Picks, Plan, BUDGET, MAX_FILE, MAX_PROGRAMS};

/// The plan that `plan::select` gives for rules 1, 4 and 5 of SL-D10 (`reported`, `work`), or `None`.
fn sel(root: &Path, reported: Option<&str>, work: Option<&str>, until: Instant) -> Option<Plan> {
    match plan::select(root, &Picks { reported, work, ..Picks::default() }, until) {
        Outcome::Plan(p) => Some(p),
        _ => None,
    }
}

/// The plan of `program` at `root` by the production entry `plan::select` (rule 1, `reported`); `None` unless the plan
/// is the one of `program`, so the scan (rule 5) cannot stand in for it.
fn read(root: &Path, program: &str, until: Instant) -> Option<Plan> {
    sel(root, Some(program), None, until).filter(|p| p.program == program)
}

/// An `until` that does not pass during a test.
fn far() -> Instant {
    Instant::now() + Duration::from_secs(24 * 3600)
}

/// The path of a file of `tests/fixtures/plan/`.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plan").join(name)
}

/// The text of a file of `tests/fixtures/plan/`.
fn fixture_text(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).unwrap()
}

/// Writes `graph` (and `history` when given) to `<root>/docs/work/<program>/`.
fn setup(root: &Path, program: &str, graph: &str, history: Option<&str>) -> PathBuf {
    let dir = root.join("docs/work").join(program);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("graph.md"), graph).unwrap();
    if let Some(h) = history {
        std::fs::write(dir.join("history.md"), h).unwrap();
    }
    dir
}

/// The good fixture as program `program`.
fn setup_fixture(root: &Path, program: &str) -> PathBuf {
    setup(root, program, &fixture_text("graph.md"), Some(&fixture_text("history.md")))
}

/// The value lines of `expected.txt` as a `Plan` of program `fx`; `#` lines are skipped.
fn expected() -> Plan {
    let mut p = Plan { program: "fx".into(), ..Plan::default() };
    let list = |v: &str| -> Vec<String> {
        if v == "—" {
            Vec::new()
        } else {
            v.split(',').map(|s| s.trim().to_string()).collect()
        }
    };
    for line in fixture_text("expected.txt").lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let (k, v) = line.split_once(':').unwrap();
        let v = v.trim();
        match k {
            "total" => p.total = v.parse().unwrap(),
            "done" => p.done = v.parse().unwrap(),
            "running" => p.running = list(v),
            "blocked" => p.blocked = list(v),
            "ready" => p.ready = list(v),
            other => panic!("unknown key {other}"),
        }
    }
    p
}

// ---------------------------------------------------------------- group A

#[test]
fn planread_constants() {
    assert_eq!(BUDGET, Duration::from_millis(200));
    assert_eq!(MAX_FILE, 1 << 20);
    assert_eq!(MAX_PROGRAMS, 64);
}

#[test]
fn planread_program_name() {
    for good in ["fx", "a", "A.b_c-9", "x.", "-a", &"a".repeat(48)] {
        assert!(plan::program_name(good), "{good} is a program name");
    }
    for bad in ["", &"a".repeat(49), ".x", "..", "..x", "a/b", "a\\b", "a b", "é"] {
        assert!(!plan::program_name(bad), "{bad} is not a program name");
    }
}

#[test]
fn planread_root_of() {
    let tmp = tempfile::tempdir().unwrap();
    let main = tmp.path().join("main");
    assert_eq!(plan::root_of(&main.join(".git")), Some(main.clone()));
    assert_eq!(plan::root_of(&tmp.path().join("repo.git")), None);
    assert_eq!(plan::root_of(Path::new(".git")), None);
    assert_eq!(plan::root_of(&main.join(".git/worktrees/x")), None);
}

#[test]
fn planread_read_capped_size_bound() {
    let tmp = tempfile::tempdir().unwrap();
    let ten = tmp.path().join("ten");
    std::fs::write(&ten, b"0123456789").unwrap();
    assert_eq!(plan::read_capped(&ten, 10), Some(b"0123456789".to_vec()));
    assert_eq!(plan::read_capped(&ten, 9), None);
    let empty = tmp.path().join("empty");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(plan::read_capped(&empty, 10), Some(Vec::new()));
    assert_eq!(plan::read_capped(&tmp.path().join("missing"), 10), None);
}

#[test]
fn planread_read_capped_not_regular() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(plan::read_capped(tmp.path(), MAX_FILE), None);
    #[cfg(unix)]
    {
        let good = tmp.path().join("good");
        std::fs::write(&good, b"text").unwrap();
        assert_eq!(plan::read_capped(&good, MAX_FILE), Some(b"text".to_vec()));
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&good, &link).unwrap();
        assert_eq!(plan::read_capped(&link, MAX_FILE), None);
        let fifo = tmp.path().join("fifo");
        mkfifo(&fifo);
        // No writer: a read that waits hangs here.
        assert_eq!(plan::read_capped(&fifo, MAX_FILE), None);
    }
}

#[test]
fn planread_prints_nothing() {
    let src = include_str!("../src/plan.rs");
    for word in ["print!", "println!", "eprint", "dbg!", "stdout", "stderr"] {
        assert!(!src.contains(word), "plan.rs holds {word}");
    }
}

/// Makes a FIFO at `path`.
#[cfg(unix)]
fn mkfifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `c` is a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
}

// ---------------------------------------------------------------- group B

/// The good fixture with `from` replaced by `to` in `graph.md`.
fn graph_with(from: &str, to: &str) -> String {
    let g = fixture_text("graph.md");
    assert!(g.contains(from), "the fixture holds {from}");
    g.replacen(from, to, 1)
}

/// Asserts that the good fixture gives the expected plan (the control of a `None` test).
fn assert_control() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
}

/// `read` of `graph` (and the good `history.md`) as program `fx`.
fn read_graph(graph: &str) -> Option<Plan> {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", graph, Some(&fixture_text("history.md")));
    read(tmp.path(), "fx", far())
}

#[test]
fn planread_fixture_holds_each_case() {
    let g = fixture_text("graph.md");
    let h = fixture_text("history.md");
    for state in ["| TODO |", "| PLANNED |", "| IN-PROGRESS |", "| DONE |", "| BLOCKED(", "| DROPPED("] {
        assert!(g.contains(state), "graph.md holds the state {state}");
    }
    assert!(g.contains("`a | b`"), "a | in a code span");
    assert!(g.contains("| H-1 | TODO |") && h.contains("| H-1 |"), "a dependency on a history.md row");
    assert!(g.contains("| Z-99 |"), "a dependency that names no row");
    assert!(!g.lines().any(|l| l.starts_with("| Z-99 ")) && !h.contains("Z-99"), "Z-99 is no id");
}

#[test]
fn planread_fixture_matches_work_graph_script() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    let e = expected();
    assert_eq!((e.total, e.done), (10, 3));
    assert_eq!(read(tmp.path(), "fx", far()), Some(e));
}

#[test]
fn planread_history_absent() {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", &fixture_text("graph.md"), None);
    let p = read(tmp.path(), "fx", far()).expect("graph.md alone is read");
    assert_eq!(p.total, 8);
    assert_eq!(p.done, 1);
    assert_eq!(p.running, vec!["F-2"]);
    assert_eq!(p.blocked, vec!["F-3"]);
    assert!(p.ready.is_empty(), "F-5 and F-6 lose their history dependency: {:?}", p.ready);
}

#[test]
fn planread_crlf_same_as_lf() {
    let tmp = tempfile::tempdir().unwrap();
    let crlf = |s: String| s.replace('\n', "\r\n");
    setup(tmp.path(), "fx", &crlf(fixture_text("graph.md")), Some(&crlf(fixture_text("history.md"))));
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
}

#[test]
fn planread_tier_header() {
    let g = graph_with("| State | Capability | Refs |", "| State | Tier | Refs |");
    assert_eq!(read_graph(&g), Some(expected()));
}

#[test]
fn planread_escaped_pipe() {
    let g = graph_with("| Done in the graph |", "| Done in the graph \\| with an escaped pipe |");
    assert_eq!(read_graph(&g), Some(expected()));
}

#[test]
fn planread_malformed_no_marker() {
    assert_control();
    assert_eq!(read_graph(&fixture_text("no-marker.md")), None);
    assert_eq!(read_graph(&graph_with("<!-- work-graph -->", "")), None);
}

#[test]
fn planread_malformed_no_node_row() {
    assert_control();
    assert_eq!(read_graph(&fixture_text("no-row.md")), None);
}

#[test]
fn planread_malformed_cell_count() {
    assert_control();
    assert_eq!(read_graph(&fixture_text("five-cells.md")), None);
    let seven = format!("{}| F-10 | Seven | — | TODO | implementation | — | extra |\n", fixture_text("graph.md"));
    assert_eq!(read_graph(&seven), None);
}

#[test]
fn planread_malformed_id() {
    assert_control();
    assert_eq!(read_graph(&fixture_text("bad-id.md")), None);
}

#[test]
fn planread_malformed_state() {
    assert_control();
    assert_eq!(read_graph(&fixture_text("bad-state.md")), None);
    assert_eq!(read_graph(&graph_with("BLOCKED(the operator decides)", "BLOCKED()")), None);
    assert_eq!(read_graph(&graph_with("| — | DONE |", "| — | done |")), None);
}

#[test]
fn planread_malformed_duplicate_across_files() {
    assert_control();
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", &fixture_text("graph.md"), Some(&fixture_text("dup-history.md")));
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

#[test]
fn planread_malformed_duplicate_in_graph() {
    assert_control();
    let dup = format!("{}| F-1 | Again | — | TODO | implementation | — |\n", fixture_text("graph.md"));
    assert_eq!(read_graph(&dup), None);
}

/// `read` of the good `graph.md` with `history` as `history.md`, as program `fx`.
fn read_history(history: &str) -> Option<Plan> {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", &fixture_text("graph.md"), Some(history));
    read(tmp.path(), "fx", far())
}

/// The good fixture `history.md` with `from` replaced by `to`.
fn history_with(from: &str, to: &str) -> String {
    let h = fixture_text("history.md");
    assert!(h.contains(from), "the history fixture holds {from}");
    h.replacen(from, to, 1)
}

#[test]
fn planread_malformed_history() {
    // control: the good history.md (it has no `<!-- work-graph -->` marker, as WG writes it; D3).
    assert!(!fixture_text("history.md").contains("<!-- work-graph -->"));
    assert_eq!(read_history(&fixture_text("history.md")), Some(expected()));
    let row = "| H-1 | Done in the history | — | DONE | implementation | — |";
    let cases = [
        ("bad id", history_with("| H-1 |", "| h-1 |")),
        ("bad state", history_with("| — | DONE |", "| — | WAITING |")),
        ("five cells", history_with(row, "| H-1 | Done in the history | — | DONE | implementation |")),
        ("seven cells", history_with(row, &format!("{row} extra |"))),
    ];
    for (name, history) in cases {
        assert_eq!(read_history(&history), None, "history.md case {name}");
    }
}

#[test]
fn planread_history_dropped_row_not_in_total() {
    // SL§6.6: total is the rows of both files whose state is not DROPPED(…).
    let history = format!("{}| H-3 | Dropped in the history | — | DROPPED(merged into H-2) | — | — |\n", fixture_text("history.md"));
    let p = read_history(&history).expect("a DROPPED history row is valid");
    assert_eq!(p, expected());
    assert_eq!((p.total, p.done), (10, 3));
}

/// `text` padded with a trailing run of blank lines to `len` bytes.
fn padded(text: &str, len: u64) -> String {
    let mut s = text.to_string();
    s.push_str(&"\n".repeat(len as usize - text.len()));
    assert_eq!(s.len() as u64, len);
    s
}

#[test]
fn planread_graph_above_one_mib() {
    let g = fixture_text("graph.md");
    assert_eq!(read_graph(&padded(&g, MAX_FILE)), Some(expected()));
    assert_eq!(read_graph(&padded(&g, MAX_FILE + 1)), None);
}

#[test]
fn planread_history_above_one_mib() {
    let tmp = tempfile::tempdir().unwrap();
    let h = fixture_text("history.md");
    setup(tmp.path(), "fx", &fixture_text("graph.md"), Some(&padded(&h, MAX_FILE)));
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
    setup(tmp.path(), "fx", &fixture_text("graph.md"), Some(&padded(&h, MAX_FILE + 1)));
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

#[test]
fn planread_missing_graph() {
    assert_control();
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(read(tmp.path(), "fx", far()), None);
    let dir = tmp.path().join("docs/work/fx");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("history.md"), fixture_text("history.md")).unwrap();
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

/// `text` with a `0xFF` byte in place of the Refs cell of the row that starts with `row`.
fn with_bad_byte(text: &str, row: &str) -> Vec<u8> {
    let marked = text.replacen(&format!("{row} — |"), &format!("{row} @@ |"), 1);
    let (a, b) = marked.split_once("@@").expect("the row is in the text");
    [a.as_bytes(), &[0xFF], b.as_bytes()].concat()
}

#[test]
fn planread_non_utf8() {
    assert_control();
    let tmp = tempfile::tempdir().unwrap();
    let dir = setup_fixture(tmp.path(), "fx");
    let row = "| F-1 | Done in the graph | — | DONE | implementation |";
    std::fs::write(dir.join("graph.md"), with_bad_byte(&fixture_text("graph.md"), row)).unwrap();
    assert_eq!(read(tmp.path(), "fx", far()), None);
    let dir = setup_fixture(tmp.path(), "fx");
    let row = "| H-1 | Done in the history | — | DONE | implementation |";
    std::fs::write(dir.join("history.md"), with_bad_byte(&fixture_text("history.md"), row)).unwrap();
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

#[test]
fn planread_bad_program_not_read() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    setup_fixture(tmp.path(), "..x");
    setup_fixture(tmp.path(), "a/b");
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
    assert_eq!(read(tmp.path(), "..x", far()), None);
    assert_eq!(read(tmp.path(), "a/b", far()), None);
    assert_eq!(read(tmp.path(), "../work/fx", far()), None);
}

#[cfg(unix)]
#[test]
fn planread_fifo_at_graph() {
    assert_control();
    let tmp = tempfile::tempdir().unwrap();
    let dir = setup_fixture(tmp.path(), "fx");
    std::fs::remove_file(dir.join("graph.md")).unwrap();
    mkfifo(&dir.join("graph.md"));
    // No writer: a read that waits hangs here.
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

/// The good fixture as `fx`, with `name` replaced by a symbolic link to a copy in another folder.
#[cfg(unix)]
fn symlink_case(name: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let elsewhere = tmp.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(name), fixture_text(name)).unwrap();
    let dir = setup_fixture(tmp.path(), "fx");
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
    std::fs::remove_file(dir.join(name)).unwrap();
    std::os::unix::fs::symlink(elsewhere.join(name), dir.join(name)).unwrap();
    assert_eq!(read(tmp.path(), "fx", far()), None);
}

#[cfg(unix)]
#[test]
fn planread_symlink_at_graph() {
    symlink_case("graph.md");
}

#[cfg(unix)]
#[test]
fn planread_symlink_at_history() {
    symlink_case("history.md");
}

#[test]
fn planread_until_past() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    assert_eq!(read(tmp.path(), "fx", far()), Some(expected()));
    let past = Instant::now();
    assert_eq!(read(tmp.path(), "fx", past), None);
    // select: rule 1, rule 2 and rule 3 each give a plan with `far()`, none with a past `until`.
    let g = setup(tmp.path(), "gx", &one_row("G-1", "DONE"), None);
    assert!(g.is_dir());
    assert_eq!(sel(tmp.path(), Some("gx"), None, far()).unwrap().program, "gx");
    assert_eq!(sel(tmp.path(), None, Some("work-graph:gx/G-1"), far()).unwrap().program, "gx");
    assert_eq!(sel(tmp.path(), None, None, far()), Some(expected()));
    let past = Instant::now();
    assert_eq!(sel(tmp.path(), Some("gx"), None, past), None);
    assert_eq!(sel(tmp.path(), None, Some("work-graph:gx/G-1"), past), None);
    assert_eq!(sel(tmp.path(), None, None, past), None);
}

// ---------------------------------------------------------------- group C

/// A graph with one row `id` in state `state`.
fn one_row(id: &str, state: &str) -> String {
    format!(
        "# Work Graph\n\n<!-- work-graph -->\n\n## Nodes\n\n\
         | ID | Node | Depends | State | Capability | Refs |\n\
         |----|------|---------|-------|------------|------|\n\
         | {id} | One row | — | {state} | implementation | — |\n"
    )
}

/// The program that `select` gives, or `None`.
fn selected(root: &Path, reported: Option<&str>, work: Option<&str>) -> Option<String> {
    sel(root, reported, work, far()).map(|p| p.program)
}

/// A root with two open graphs: the fixture as `fx` and one `TODO` row as `gx`.
fn two_open() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    setup(tmp.path(), "gx", &one_row("G-1", "TODO"), None);
    tmp
}

#[test]
fn planread_select_rule1_reported() {
    let tmp = two_open();
    assert_eq!(selected(tmp.path(), Some("gx"), None).as_deref(), Some("gx"));
    assert_eq!(sel(tmp.path(), Some("fx"), Some("work-graph:gx/G-1"), far()), Some(expected()));
}

#[test]
fn planread_select_rule2_work_item() {
    let tmp = two_open();
    assert_eq!(selected(tmp.path(), None, Some("work-graph:gx/G-1")).as_deref(), Some("gx"));
    assert_eq!(selected(tmp.path(), None, Some("work-graph:fx/F-2")).as_deref(), Some("fx"));
}

#[test]
fn planread_select_rule3_one_open_graph() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    setup(tmp.path(), "cx", &one_row("C-1", "DONE"), None);
    assert_eq!(sel(tmp.path(), None, None, far()), Some(expected()));
}

#[test]
fn planread_select_rule4_none() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(selected(tmp.path(), None, None), None);
    setup(tmp.path(), "cx", &one_row("C-1", "DONE"), None);
    assert_eq!(selected(tmp.path(), None, None), None);
    // control: an open row makes the graph open.
    setup(tmp.path(), "cx", &one_row("C-1", "BLOCKED(why)"), None);
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("cx"));
}

#[test]
fn planread_select_two_open_graphs_none() {
    let tmp = two_open();
    assert_eq!(selected(tmp.path(), None, None), None);
    assert_eq!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::Ambiguous(2));
    // control: with `gx` closed, rule 3 gives `fx`.
    setup(tmp.path(), "gx", &one_row("G-1", "DONE"), None);
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("fx"));
}

#[test]
fn planread_select_reported_without_graph_goes_to_rule2() {
    let tmp = two_open();
    assert_eq!(selected(tmp.path(), Some("nx"), Some("work-graph:gx/G-1")).as_deref(), Some("gx"));
    setup(tmp.path(), "fx", &fixture_text("no-marker.md"), None);
    assert_eq!(selected(tmp.path(), Some("fx"), Some("work-graph:gx/G-1")).as_deref(), Some("gx"));
}

#[test]
fn planread_select_other_work_source_goes_to_rule3() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    setup(tmp.path(), "gx", &one_row("G-1", "DONE"), None);
    // control: the form `work-graph:<program>/<node>` selects the closed graph `gx`.
    assert_eq!(selected(tmp.path(), None, Some("work-graph:gx/G-1")).as_deref(), Some("gx"));
    for work in ["beads:bd-1", "github:o/r#3", "work-graph:", "work-graph:gx", "work-graph:gx/", "work-graph:../x/N"] {
        assert_eq!(selected(tmp.path(), None, Some(work)).as_deref(), Some("fx"), "work {work}");
    }
}

#[test]
fn planread_select_bad_reported_name() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "fx");
    setup(tmp.path(), ".fx", &one_row("D-1", "DONE"), None);
    setup(tmp.path(), "a/b", &one_row("A-1", "DONE"), None);
    for reported in ["../fx", "a/b", ".fx"] {
        assert_eq!(selected(tmp.path(), Some(reported), None).as_deref(), Some("fx"), "reported {reported}");
    }
}

#[test]
fn planread_select_rule3_skips_malformed() {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "mx", &fixture_text("no-marker.md"), None);
    setup_fixture(tmp.path(), "fx");
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("fx"));
}

#[test]
fn planread_rule3_takes_64_folders() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..=64 {
        let state = if i == 64 { "TODO" } else { "DONE" };
        setup(tmp.path(), &format!("p{i:02}"), &one_row(&format!("P-{i}"), state), None);
    }
    assert_eq!(selected(tmp.path(), None, None), None);
    std::fs::remove_dir_all(tmp.path().join("docs/work/p00")).unwrap();
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("p64"));
}

#[test]
fn planread_dotdot_folder() {
    let tmp = tempfile::tempdir().unwrap();
    setup_fixture(tmp.path(), "..x");
    assert_eq!(selected(tmp.path(), None, None), None);
    setup_fixture(tmp.path(), "fx");
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("fx"));
}

#[cfg(unix)]
#[test]
fn planread_rule3_skips_linked_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = setup_fixture(&tmp.path().join("outside"), "lx");
    std::fs::create_dir_all(tmp.path().join("docs/work")).unwrap();
    std::os::unix::fs::symlink(&outside, tmp.path().join("docs/work/lx")).unwrap();
    assert_eq!(selected(tmp.path(), None, None), None);
    std::fs::remove_file(tmp.path().join("docs/work/lx")).unwrap();
    setup_fixture(tmp.path(), "lx");
    assert_eq!(selected(tmp.path(), None, None).as_deref(), Some("lx"));
}

// ---------------------------------------------------------------- the run graph, the pick, other folders

/// Writes `graph` to `<root>/<rel>/graph.md`.
fn setup_at(root: &Path, rel: &str, graph: &str) {
    let dir = root.join(rel);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("graph.md"), graph).unwrap();
}

/// The program that `select` gives for `picks`, or `None`.
fn pick_program(root: &Path, picks: &Picks) -> Option<String> {
    match plan::select(root, picks, far()) {
        Outcome::Plan(p) => Some(p.program),
        _ => None,
    }
}

#[test]
fn planpick_two_open_programs_are_ambiguous_and_the_count_is_the_open_programs() {
    let tmp = two_open();
    setup(tmp.path(), "hx", &one_row("H-1", "PLANNED"), None);
    setup(tmp.path(), "dx", &one_row("D-1", "DONE"), None);
    assert_eq!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::Ambiguous(3));
    assert_eq!(plan::select(tmp.path(), &Picks::default(), Instant::now()), Outcome::None);
}

#[test]
fn planpick_order_is_report_pick_run_graph_work_scan() {
    let tmp = two_open();
    setup_at(tmp.path(), "docs/sdlc/rx", &one_row("R-1", "TODO"));
    let all = Picks { reported: Some("gx"), picked: Some("fx"), run_graph: Some("docs/sdlc/rx/graph.md"), work: Some("work-graph:gx/G-1") };
    assert_eq!(pick_program(tmp.path(), &all).as_deref(), Some("gx"), "1 the report");
    let all = Picks { reported: None, ..all };
    assert_eq!(pick_program(tmp.path(), &all).as_deref(), Some("fx"), "2 the pick");
    let all = Picks { picked: None, ..all };
    assert_eq!(pick_program(tmp.path(), &all).as_deref(), Some("rx"), "3 the run graph");
    let all = Picks { run_graph: None, ..all };
    assert_eq!(pick_program(tmp.path(), &all).as_deref(), Some("gx"), "4 ZYGO_WORK");
    let all = Picks { work: None, ..all };
    assert_eq!(plan::select(tmp.path(), &all, far()), Outcome::Ambiguous(3), "6 ambiguous");
}

#[test]
fn planpick_a_rule_without_a_plan_passes_to_the_next() {
    let tmp = two_open();
    let picks = Picks { reported: Some("nx"), picked: Some("../fx"), run_graph: Some("docs/work/nx/graph.md"), work: Some("work-graph:gx/G-1") };
    assert_eq!(pick_program(tmp.path(), &picks).as_deref(), Some("gx"));
}

#[test]
fn planpick_the_run_graph_is_a_graph_file_or_a_folder_below_the_root() {
    let tmp = two_open();
    setup_at(tmp.path(), "docs/sdlc/rx", &one_row("R-1", "DONE"));
    for graph in ["docs/sdlc/rx/graph.md", "docs/sdlc/rx", "./docs/sdlc/rx/graph.md"] {
        let picks = Picks { run_graph: Some(graph), ..Picks::default() };
        assert_eq!(pick_program(tmp.path(), &picks).as_deref(), Some("rx"), "{graph}");
    }
    for graph in ["../docs/work/fx/graph.md", "/etc/graph.md", "graph.md", "", "docs/work/../work/fx/graph.md"] {
        let picks = Picks { run_graph: Some(graph), ..Picks::default() };
        assert_eq!(plan::select(tmp.path(), &picks, far()), Outcome::Ambiguous(2), "{graph:?} is not read");
    }
}

/// The one path rule of the run record: `docs/<dir>/<program>[/graph.md]` (see `plan::graph_text`).
#[test]
fn planpick_graph_text_is_the_one_path_rule() {
    for (text, want) in [
        ("docs/work/fx/graph.md", Some("docs/work/fx/graph.md")),
        ("./docs/work/fx/", Some("docs/work/fx")),
        ("fx", Some("fx")),
        ("graph.md", None),
        ("fx/graph.md", None),
        ("docs/work/fx/sub/graph.md", None),
        ("docs/work", None),
        ("docs/.git/fx", None),
        ("docs/work/f x", None),
        ("docs/work/fx/notes.md", None),
        ("../docs/work/fx", None),
        ("/docs/work/fx", None),
        ("", None),
    ] {
        assert_eq!(plan::graph_text(text).as_deref(), want, "{text:?}");
    }
    let tmp = two_open();
    for graph in ["fx/graph.md", "docs/work/fx/sub/graph.md"] {
        let picks = Picks { run_graph: Some(graph), ..Picks::default() };
        assert_eq!(plan::select(tmp.path(), &picks, far()), Outcome::Ambiguous(2), "{graph:?} is not read");
    }
}

/// A symbolic link at `docs/<dir>` or at the program folder is not followed: not by the scan, by a name pick or by the
/// run record (the same rule for all three).
#[cfg(unix)]
#[test]
fn planpick_a_symlinked_docs_folder_or_program_folder_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("outside");
    setup_at(&outside, "linked/lx", &one_row("L-1", "TODO"));
    setup_at(&outside, "real/px", &one_row("P-1", "TODO"));
    std::fs::create_dir_all(tmp.path().join("docs/work")).unwrap();
    // `docs/sdlc` is a link to a folder with a program, and `docs/specs/px` is a link to a program folder.
    std::os::unix::fs::symlink(outside.join("linked"), tmp.path().join("docs/sdlc")).unwrap();
    std::fs::create_dir_all(tmp.path().join("docs/specs")).unwrap();
    std::os::unix::fs::symlink(outside.join("real/px"), tmp.path().join("docs/specs/px")).unwrap();
    assert_eq!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::None, "the scan");
    for picks in [
        Picks { reported: Some("lx"), ..Picks::default() },
        Picks { reported: Some("px"), ..Picks::default() },
        Picks { run_graph: Some("docs/sdlc/lx/graph.md"), ..Picks::default() },
        Picks { run_graph: Some("docs/specs/px"), ..Picks::default() },
    ] {
        assert_eq!(plan::select(tmp.path(), &picks, far()), Outcome::None, "{picks:?}");
    }
    // The same program as a real folder is read.
    std::fs::remove_file(tmp.path().join("docs/sdlc")).unwrap();
    setup_at(tmp.path(), "docs/sdlc/lx", &one_row("L-1", "TODO"));
    let picks = Picks { run_graph: Some("docs/sdlc/lx/graph.md"), ..Picks::default() };
    assert_eq!(pick_program(tmp.path(), &picks).as_deref(), Some("lx"));
}

#[test]
fn planpick_the_run_graph_can_be_a_bare_program_name() {
    let tmp = two_open();
    setup_at(tmp.path(), "docs/sdlc/rx", &one_row("R-1", "DONE"));
    let picks = Picks { run_graph: Some("rx"), ..Picks::default() };
    assert_eq!(pick_program(tmp.path(), &picks).as_deref(), Some("rx"));
    let picks = Picks { run_graph: Some("gx"), ..Picks::default() };
    assert_eq!(pick_program(tmp.path(), &picks).as_deref(), Some("gx"));
}

#[test]
fn planpick_the_scan_reads_other_docs_folders_after_docs_work() {
    let tmp = tempfile::tempdir().unwrap();
    setup_at(tmp.path(), "docs/sdlc/ranch-hub-mvp", &one_row("R-1", "TODO"));
    let p = plan::select(tmp.path(), &Picks::default(), far());
    assert_eq!(p, Outcome::Plan(Plan { program: "ranch-hub-mvp".into(), total: 1, ready: vec!["R-1".into()], ..Plan::default() }));
    // A graph with no marker is not a graph; a folder of docs without a graph is skipped.
    setup_at(tmp.path(), "docs/specs/nx", &fixture_text("no-marker.md"));
    std::fs::create_dir_all(tmp.path().join("docs/empty/zx")).unwrap();
    assert!(matches!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::Plan(_)));
    // An open program of `docs/work` and one of `docs/sdlc` are two open programs.
    setup(tmp.path(), "fx", &one_row("F-1", "TODO"), None);
    assert_eq!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::Ambiguous(2));
    // A name pick finds the program in either folder; `docs/work` is first for a name in both.
    let by = |name| pick_program(tmp.path(), &Picks { picked: Some(name), ..Picks::default() });
    assert_eq!(by("ranch-hub-mvp").as_deref(), Some("ranch-hub-mvp"));
    setup_at(tmp.path(), "docs/sdlc/fx", &one_row("S-1", "DONE"));
    let picked = plan::select(tmp.path(), &Picks { picked: Some("fx"), ..Picks::default() }, far());
    assert_eq!(picked, Outcome::Plan(Plan { program: "fx".into(), total: 1, ready: vec!["F-1".into()], ..Plan::default() }));
}

#[test]
fn planpick_the_folder_bound_covers_all_scanned_folders() {
    let tmp = tempfile::tempdir().unwrap();
    for i in 0..40 {
        setup(tmp.path(), &format!("a{i:02}"), &one_row(&format!("A-{i}"), "DONE"), None);
    }
    for i in 0..=24 {
        setup_at(tmp.path(), &format!("docs/sdlc/b{i:02}"), &one_row(&format!("B-{i}"), "DONE"));
    }
    // 40 + 25 folders: the last one is the 65th and is not read.
    setup_at(tmp.path(), "docs/sdlc/b24", &one_row("B-24", "TODO"));
    assert_eq!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::None);
    std::fs::remove_dir_all(tmp.path().join("docs/work/a00")).unwrap();
    assert!(matches!(plan::select(tmp.path(), &Picks::default(), far()), Outcome::Plan(p) if p.program == "b24"));
}

/// S1: a path pick `docs/<dir>/<program>` reads only its folder; a bare name reads `docs/work` first.
#[test]
fn planpick_path_form_reads_only_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", &one_row("W-1", "TODO"), None);
    setup_at(tmp.path(), "docs/sdlc/fx", &one_row("S-1", "TODO"));
    let by = |name| match plan::select(tmp.path(), &Picks { picked: Some(name), ..Picks::default() }, far()) {
        Outcome::Plan(p) => p.ready,
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(by("docs/sdlc/fx"), vec!["S-1".to_string()]);
    assert_eq!(by("docs/sdlc/fx/graph.md"), vec!["S-1".to_string()]);
    assert_eq!(by("./docs/sdlc/fx"), vec!["S-1".to_string()]);
    assert_eq!(by("docs/work/fx"), vec!["W-1".to_string()]);
    assert_eq!(by("fx"), vec!["W-1".to_string()], "a bare name reads docs/work first");
}

#[test]
fn planpick_path_form_does_not_fall_back_to_another_folder() {
    let tmp = tempfile::tempdir().unwrap();
    setup(tmp.path(), "fx", &one_row("W-1", "DONE"), None);
    // The path names a folder with no graph: the pick is not read, and the scan gives no open program.
    let picks = Picks { picked: Some("docs/sdlc/fx"), ..Picks::default() };
    assert_eq!(plan::select(tmp.path(), &picks, far()), Outcome::None);
    // A bad path is not read either.
    let picks = Picks { picked: Some("docs/sdlc/../work/fx"), ..Picks::default() };
    assert_eq!(plan::select(tmp.path(), &picks, far()), Outcome::None);
}
