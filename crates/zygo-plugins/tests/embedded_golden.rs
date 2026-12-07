//! The embedded plugin files against their stored files (host contract design HC§6.10). `ZYGO_BLESS=1` writes the
//! stored files again. It never deletes a file: a stored file that `files()` no longer gives is a fault, also in a
//! bless run. Delete such a file by hand.

use std::path::Path;

const MANIFEST: &str = ".claude-plugin/plugin.json";

/// True when `rel` is not a safe relative path with `/` between its parts: it is empty, it holds `\` or `:`, or
/// a part of `rel.split('/')` is empty, `.` or `..`. (An absolute path has an empty first part.)
fn unsafe_path(rel: &str) -> bool {
    rel.contains('\\') || rel.contains(':') || rel.split('/').any(|part| part.is_empty() || part == "." || part == "..")
}

/// `files` with, in the file `MANIFEST` only, each `"version": "<version>"` replaced by `"version": "@VERSION@"`
/// (HC§10). The manifest is UTF-8. No other file changes.
fn masked(files: Vec<(String, Vec<u8>)>, version: &str) -> Vec<(String, Vec<u8>)> {
    files
        .into_iter()
        .map(|(name, bytes)| {
            if name != MANIFEST {
                return (name, bytes);
            }
            let text = String::from_utf8(bytes).unwrap();
            (name, text.replace(&format!("\"version\": \"{version}\""), "\"version\": \"@VERSION@\"").into_bytes())
        })
        .collect()
}

/// The faults of the stored files under `root` against `got`, one line for each fault, in this order: one line
/// for each entry of `got` in its order, then the stored files that `got` does not name, sorted. An entry with an
/// unsafe path is a fault, and is not read and not written. `bless` writes each other named file again; it never
/// deletes a file.
fn problems(root: &Path, got: &[(String, Vec<u8>)], bless: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for (name, bytes) in got {
        names.insert(name.clone());
        if unsafe_path(name) {
            lines.push(format!("{name}: not a safe relative path"));
            continue;
        }
        let file = root.join(name);
        if bless {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, bytes).unwrap();
        } else {
            match std::fs::read(&file) {
                Err(_) => lines.push(format!("{name}: missing")),
                Ok(stored) if &stored != bytes => lines.push(format!("{name}: differs from files()")),
                Ok(_) => {}
            }
        }
    }
    let mut found = Vec::new();
    files_below(root, "", &mut found);
    found.sort();
    lines.extend(found.into_iter().filter(|f| !names.contains(f)).map(|f| extra(&f)));
    lines
}

/// The fault line of a stored file that `files()` does not give. No run deletes a stored file.
fn extra(name: &str) -> String {
    format!("{name}: files() does not give this file; delete it by hand")
}

/// Each file below `dir`, to each depth, as its path below the start with the parts joined by `/`. A directory that
/// does not exist has no entry.
fn files_below(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries {
        let e = e.unwrap();
        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
        if e.file_type().unwrap().is_dir() {
            files_below(&e.path(), &format!("{name}/"), out);
        } else {
            out.push(name);
        }
    }
}

fn sample() -> Vec<(String, Vec<u8>)> {
    [(MANIFEST, "{\n  \"k\": 1\n}"), ("commands/down.md", "---\nd\n---\nbody\n"), ("skills/s/SKILL.md", "# s\n")]
        .into_iter()
        .map(|(n, b)| (n.to_string(), b.as_bytes().to_vec()))
        .collect()
}
const NONE: Vec<String> = Vec::new();
const DIFFERS: [&str; 1] = ["commands/down.md: differs from files()"];

#[test]
fn a_changed_byte_fails_the_compare() {
    let got = sample();
    let d = tempfile::tempdir().unwrap();
    assert_eq!(problems(d.path(), &got, false), [".claude-plugin/plugin.json: missing", "commands/down.md: missing", "skills/s/SKILL.md: missing"]);
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0); // no write without bless
    assert_eq!(problems(d.path(), &got, true), NONE);
    assert_eq!(problems(d.path(), &got, false), NONE);
    let f = d.path().join("commands").join("down.md");
    let good = std::fs::read(&f).unwrap();
    let mut bad = good.clone();
    bad[0] ^= 1;
    let mut longer = good.clone();
    longer.push(b'\n');
    assert_eq!(good.last(), Some(&b'\n'));
    // a changed byte, a removed trailing newline, a cut file, an empty file, an added byte
    for other in [&bad[..], &good[..good.len() - 1], &good[..good.len() / 2], &b""[..], &longer[..]] {
        std::fs::write(&f, other).unwrap();
        assert_eq!(problems(d.path(), &got, false), DIFFERS, "{other:?}");
        assert_eq!(std::fs::read(&f).unwrap(), other); // the compare writes nothing
    }
    std::fs::remove_file(&f).unwrap();
    assert_eq!(problems(d.path(), &got, false), ["commands/down.md: missing"]);
    std::fs::write(&f, &good).unwrap();
    std::fs::write(d.path().join("commands").join("extra.md"), b"x").unwrap();
    std::fs::create_dir(d.path().join("other")).unwrap();
    std::fs::write(d.path().join("other").join("plain.md"), b"x").unwrap();
    // a hidden file is a fault too
    std::fs::write(d.path().join(".claude-plugin").join("other.json"), b"x").unwrap();
    std::fs::write(d.path().join("commands").join(".x.md"), b"x").unwrap();
    assert_eq!(
        problems(d.path(), &got, false),
        [
            ".claude-plugin/other.json: files() does not give this file; delete it by hand",
            "commands/.x.md: files() does not give this file; delete it by hand",
            "commands/extra.md: files() does not give this file; delete it by hand",
            "other/plain.md: files() does not give this file; delete it by hand"
        ]
    );
    // premise 2: an unsafe path is a fault and is never written, also with bless
    let e = tempfile::tempdir().unwrap();
    let root = e.path().join("root");
    for p in ["/abs.md", "../up.md", "a/../b.md", "a//b.md", "./a.md", "a/", "", "a\\b.md", "C:/a.md"] {
        assert!(unsafe_path(p), "{p}");
        for bless in [false, true] {
            assert_eq!(problems(&root, &[(p.to_string(), b"x".to_vec())], bless), [format!("{p}: not a safe relative path")]);
        }
    }
    assert_eq!(std::fs::read_dir(e.path()).unwrap().count(), 0);
    for (p, _) in &got {
        assert!(!unsafe_path(p), "{p}");
    }
}

#[test]
fn bless_writes_the_golden_again() {
    let got = sample();
    let d = tempfile::tempdir().unwrap();
    assert_eq!(problems(d.path(), &got, true), NONE);
    for (n, bytes) in &got {
        assert_eq!(&std::fs::read(d.path().join(n)).unwrap(), bytes, "{n}");
    }
    let f = d.path().join("skills").join("s").join("SKILL.md");
    std::fs::write(&f, b"x").unwrap();
    assert_eq!(problems(d.path(), &got, true), NONE);
    assert_eq!(std::fs::read(&f).unwrap(), b"# s\n");
    let extra = d.path().join("commands").join("extra.md");
    std::fs::write(&extra, b"x").unwrap();
    assert_eq!(problems(d.path(), &got, true), ["commands/extra.md: files() does not give this file; delete it by hand"]);
    assert!(extra.exists()); // bless never deletes
}

#[test]
fn embedded_files_match_the_goldens() {
    // HC§6.12: the only test of this target that reads ZYGO_BLESS
    let bless = std::env::var("ZYGO_BLESS").as_deref() == Ok("1");
    let version = env!("CARGO_PKG_VERSION");
    // the mask (premise 1): the manifest only, the same bytes for each version
    let m =
        |v: &str| vec![(MANIFEST.to_string(), format!("{{\n  \"version\": \"{v}\"\n}}").into_bytes()), ("x.md".to_string(), v.as_bytes().to_vec())];
    let a = masked(m("9.8.7"), "9.8.7");
    assert_eq!(a[0].1, b"{\n  \"version\": \"@VERSION@\"\n}");
    assert_eq!(a[1].1, b"9.8.7");
    assert_eq!(masked(m("10.0.1"), "10.0.1")[0], a[0]);

    let raw = zygo_plugins::embedded::files();
    assert!(raw.iter().any(|(n, b)| n == MANIFEST && b.windows(version.len()).any(|w| w == version.as_bytes())));
    let got = masked(raw, version);
    // no machine value (HC§10), checked before a bless write
    for (n, bytes) in &got {
        assert!(!bytes.windows(version.len()).any(|w| w == version.as_bytes()), "{n} holds the version");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/embedded");
    let p = problems(&root, &got, bless);
    assert!(p.is_empty(), "{}", p.join("\n"));
}

/// MK§6.7: the marketplace tree that `scripts/build-marketplace.sh` writes holds the files of `files()` as
/// `plugins/zygo/`, byte for byte. The CI `test` job builds no tree, so the compare runs only when the tree exists
/// (`scripts/accept/MK-8.sh` writes it first); the generator output is the compare of `embedded_files_match_the_goldens`.
#[test]
fn the_marketplace_tree_holds_the_embedded_files_when_it_exists() {
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/marketplace/plugins/zygo");
    if !tree.is_dir() {
        eprintln!("no marketplace tree: the compare is in scripts/accept/MK-8.sh");
        return;
    }
    let p = problems(&tree, &zygo_plugins::embedded::files(), false);
    assert!(p.is_empty(), "{}", p.join("\n"));
}
