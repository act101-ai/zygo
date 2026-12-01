//! SL-9: the plan reader (status-line-design SL§6.6, SL-D10, SL-D14; acceptance items 20 to 23a).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zygo_work::plan::{self, BUDGET, MAX_FILE, MAX_PROGRAMS, Plan};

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
        if v == "—" { Vec::new() } else { v.split(',').map(|s| s.trim().to_string()).collect() }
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
