//! The output of `zygo help` and of `zygo --help` against its stored file (host contract design HC§6.10).
//! `ZYGO_BLESS=1` writes the stored files again.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use zygo_core::verbs::VERB_SPECS;

/// The names of the stored files, sorted.
const NAMES: [&str; 2] = ["cli-help.txt", "verb-help.txt"];
const NONE: Vec<String> = Vec::new();
const TEXT: &str = "zygo verbs\nhelp — text\n";

fn missing(name: &str) -> String {
    format!("{name}: missing; ZYGO_BLESS=1 with the test target help_golden writes it")
}

fn differs(name: &str) -> String {
    format!("{name}: differs from the output; ZYGO_BLESS=1 with the test target help_golden writes it again")
}

/// The fault line of the entry `name` of the golden folder that no stored file name holds.
fn stray(name: &str) -> String {
    format!("{name}: not a golden file of the test target help_golden; delete it (ZYGO_BLESS=1 deletes no file)")
}

/// The fault of the stored file `root/name` against `got`. `bless` writes the file and deletes no file.
fn problem(root: &Path, name: &str, got: &str, bless: bool) -> Option<String> {
    let file = root.join(name);
    if bless {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(&file, got).unwrap();
        return None;
    }
    match std::fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(missing(name)),
        Err(e) => Some(format!("{name}: cannot read: {e}")),
        Ok(bytes) if bytes != got.as_bytes() => Some(differs(name)),
        Ok(_) => None,
    }
}

/// One fault line (`stray`) for each entry of `root` that `names` does not hold, sorted. A folder that does not exist
/// has no entry.
fn extra(root: &Path, names: &[&str]) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<String> =
        entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| !names.contains(&n.as_str())).collect();
    found.sort();
    found.iter().map(|n| stray(n)).collect()
}

/// Fails with one line for each entry of the golden folder that is not a stored file of this target.
fn no_extra() {
    let lines = extra(&root(), &NAMES);
    assert!(lines.is_empty(), "{}", lines.join("\n"));
}

#[test]
fn a_changed_byte_fails_the_compare() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("help");
    assert_eq!(problem(&root, "a.txt", TEXT, false), Some(missing("a.txt")));
    assert!(!root.exists()); // no write without bless
    assert_eq!(problem(&root, "a.txt", TEXT, true), None);
    assert_eq!(problem(&root, "a.txt", TEXT, false), None);
    let f = root.join("a.txt");
    let good = std::fs::read(&f).unwrap();
    assert_eq!(good, TEXT.as_bytes());
    let mut changed = good.clone();
    changed[0] ^= 1;
    let mut longer = good.clone();
    longer.push(b'\n');
    // a changed byte, a removed trailing newline, a cut file, an added byte, an empty file
    for other in [&changed[..], &good[..good.len() - 1], &good[..good.len() / 2], &longer[..], &b""[..]] {
        std::fs::write(&f, other).unwrap();
        assert_eq!(problem(&root, "a.txt", TEXT, false), Some(differs("a.txt")), "{other:?}");
        assert_eq!(std::fs::read(&f).unwrap(), other); // the compare writes nothing
    }
    std::fs::remove_file(&f).unwrap();
    assert_eq!(problem(&root, "a.txt", TEXT, false), Some(missing("a.txt")));
    // a read error that is not "not found" is not "missing": the name is a folder
    std::fs::create_dir(&f).unwrap();
    let fault = problem(&root, "a.txt", TEXT, false).unwrap();
    assert!(fault.starts_with("a.txt: cannot read: "), "{fault}");
    assert!(fault.len() > "a.txt: cannot read: ".len(), "{fault}");
    std::fs::remove_dir(&f).unwrap();
    std::fs::write(&f, &good).unwrap();
    assert_eq!(extra(&root, &["a.txt"]), NONE);
    std::fs::write(root.join("b.txt"), b"x").unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    assert_eq!(extra(&root, &["a.txt"]), [stray("b.txt"), stray("sub")]);
    assert_eq!(extra(&d.path().join("absent"), &["a.txt"]), NONE);
}

#[test]
fn bless_writes_the_golden_again() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("deep").join("help"); // bless makes the folders
    let f = root.join("a.txt");
    assert_eq!(problem(&root, "a.txt", TEXT, true), None);
    assert_eq!(std::fs::read(&f).unwrap(), TEXT.as_bytes());
    std::fs::write(&f, b"x").unwrap();
    assert_eq!(problem(&root, "a.txt", TEXT, true), None);
    assert_eq!(std::fs::read(&f).unwrap(), TEXT.as_bytes());
    // bless deletes no file: an extra file stays and is still a fault
    std::fs::write(root.join("b.txt"), b"x").unwrap();
    assert_eq!(problem(&root, "a.txt", TEXT, true), None);
    assert_eq!(std::fs::read(root.join("b.txt")).unwrap(), b"x");
    assert_eq!(extra(&root, &["a.txt"]), [stray("b.txt")]);
}

/// HC§6.12: the one read of `ZYGO_BLESS` in this target.
fn bless() -> bool {
    std::env::var("ZYGO_BLESS").as_deref() == Ok("1")
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/help")
}

/// `text` with the program file name `exe` of the clap usage line changed to `zygo` (`zygo.exe` on Windows).
fn plain(text: &str, exe: &str) -> String {
    text.replace(&format!("Usage: {exe} "), "Usage: zygo ")
}

/// The stdout of `zygo <args>` with an empty home, no session, no repository and no variable of this process.
/// `PATH` is the empty home, so the child finds no `git`. The wait has no deadline.
fn output_of(args: &[&str]) -> String {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    // the home as the child can see it through a link (macOS: /var is a link) or in the long form (Windows)
    let real = std::fs::canonicalize(home).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    cmd.args(args)
        .env_clear()
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("APPDATA", home)
        .env("ZYGO_CONFIG", home.join("config.toml"))
        .env("PATH", home)
        .current_dir(home)
        .stdin(Stdio::null());
    #[cfg(windows)]
    if let Some(v) = std::env::var_os("SystemRoot") {
        cmd.env("SystemRoot", v);
    }
    let out = cmd.output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "", "{args:?}");
    assert_eq!(out.status.code(), Some(0), "{args:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    // no machine value (HC§10): the home of this run and the version
    assert!(!text.contains(&*home.to_string_lossy()), "{args:?} holds the home path");
    assert!(!text.contains(&*real.to_string_lossy()), "{args:?} holds the canonical home path");
    assert!(!text.contains(env!("CARGO_PKG_VERSION")), "{args:?} holds the version");
    let exe = Path::new(env!("CARGO_BIN_EXE_zygo")).file_name().unwrap().to_str().unwrap();
    plain(&text, exe)
}

#[test]
fn verb_help_matches_the_golden() {
    let text = output_of(&["help"]);
    // one head line, then one line for each verb of the table, in table order
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1 + VERB_SPECS.len(), "{text}");
    for (i, s) in VERB_SPECS.iter().enumerate() {
        assert!(lines[i + 1].starts_with(&format!("{} ", s.name)), "{}", lines[i + 1]);
    }
    assert_eq!(problem(&root(), "verb-help.txt", &text, bless()), None);
    no_extra();
}

#[test]
fn cli_help_matches_the_golden() {
    assert_eq!(plain("Usage: zygo.exe <COMMAND>\n", "zygo.exe"), "Usage: zygo <COMMAND>\n");
    let text = output_of(&["--help"]);
    assert!(text.lines().any(|l| l == "Usage: zygo <COMMAND>"), "{text}");
    assert_eq!(problem(&root(), "cli-help.txt", &text, bless()), None);
    no_extra();
}
