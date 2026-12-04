//! The boundary check (K§6.1.4, K§11 item 26): no string literal outside the client descriptors has a whole value
//! that equals a registered client name.
//!
//! The scan parses each `crates/*/src/**/*.rs` file with `syn` and walks each token, also the token streams inside
//! macro calls and attributes. It flags each string literal (normal, raw, byte or C string) whose whole value equals a
//! name read from `Agent::ALL` at test time: the `spec()` id, program, verb and config folder, the `Debug` kind name
//! and the display name. Doc attributes are not scanned. The subtree of each `syn` node with a test-only outer `cfg` is
//! skipped, as is the module or file of a test-only inner `cfg` and the file of an out-of-line `#[cfg(test)] mod x;`.
//! The allowed folders and the entries of `docs/conformance/boundary-exceptions.toml` are not flagged.
//!
//! The line and column of each literal come from its span, with the `span-locations` feature of `proc-macro2`. Each
//! string literal of the token stream must be reached by the walk; a literal it does not reach fails the test, so the
//! walk cannot miss a part of the tree.

mod boundary_scan;

use std::collections::BTreeSet;

use boundary_scan::{parse_exceptions, render, tree, Exception, Violation, REASON_MAX};
use zygo_core::Agent;

/// The folders whose files may hold a registered name (K§6.1.4).
const ALLOWED: [&str; 3] = ["crates/zygo-core/src/client/", "crates/zygo-launch/src/client/", "crates/zygo/src/cmd/client/"];

/// The exception list, relative to the workspace root.
const LIST: &str = "docs/conformance/boundary-exceptions.toml";

/// The registered names, read from `Agent::ALL` (K§6.1.4).
fn registered_names() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for a in Agent::ALL {
        let s = a.spec();
        names.extend([s.id, s.program, s.verb, s.config_dir, s.name].map(String::from));
        names.insert(format!("{a:?}"));
    }
    names
}

/// The boundary scan of the client names over `files`, with `exceptions` (the shared scan of `boundary_scan`).
fn scan(files: &[(String, String)], exceptions: &[Exception]) -> Vec<Violation> {
    boundary_scan::scan(files, exceptions, &registered_names(), &ALLOWED)
}

fn the_list() -> Vec<Exception> {
    boundary_scan::read_list(LIST)
}

// The tests.

const PLANTED: &str = "crates/planted/src/lib.rs";

fn planted(source: &str) -> Vec<Violation> {
    scan(&[(PLANTED.to_string(), source.to_string())], &[])
}

/// The planted source fails on exactly one literal, written as `literal`.
fn assert_fails(source: &str, literal: &str) {
    let v = planted(source);
    assert!(v.len() == 1 && v[0].literal == literal && v[0].file == PLANTED, "expected one violation {literal}, got:\n{}", render(&v));
}

fn assert_passes(source: &str) {
    let v = planted(source);
    assert!(v.is_empty(), "expected no violation, got:\n{}", render(&v));
}

fn assert_registered(name: &str) {
    assert!(registered_names().contains(name), "{name:?} is not a registered name: {:?}", registered_names());
}

#[test]
fn tree_passes_with_the_list() {
    let files = tree();
    let list = the_list();
    for e in &list {
        assert!(files.iter().any(|(p, _)| *p == e.file), "{LIST}: {} is not a scanned file", e.file);
    }
    let v = scan(&files, &list);
    assert!(v.is_empty(), "client names outside the client descriptors (K§6.1.4):\n{}", render(&v));
}

#[test]
fn tree_without_the_list_fails_on_listed_files_only() {
    let v = scan(&tree(), &[]);
    assert!(v.iter().any(|v| v.file == "crates/zygo-work/src/guards.rs"), "the guard literals are not seen:\n{}", render(&v));
    let list = the_list();
    for e in &list {
        assert!(v.iter().any(|v| v.file == e.file), "{LIST}: {} has no literal that the entry excepts", e.file);
    }
    assert!(v.iter().all(|v| list.iter().any(|e| e.file == v.file)), "violations outside the listed files:\n{}", render(&v));
}

#[test]
fn planted_claude_literal_in_another_file_fails() {
    assert_registered("claude");
    let mut files = tree();
    let planted = "crates/zygo-work/src/planted.rs";
    files.push((planted.to_string(), "pub fn client() -> &'static str {\n    \"claude\"\n}\n".to_string()));
    let v = scan(&files, &the_list());
    assert_eq!(render(&v), "crates/zygo-work/src/planted.rs:2:5 \"claude\"\n");
}

#[test]
fn unknown_list_key_is_refused() {
    let entry = concat!("[[exception]]\nfile = \"crates/a/src/b.rs\"\nitem = \"f\"\n", "reason = \"r\"\napproved = \"operator, 2026-11-25\"\n",);
    assert!(parse_exceptions(entry).is_ok());
    let unknown = format!("{entry}scope = \"file\"\n");
    assert!(parse_exceptions(&unknown).is_err(), "an unknown key in an entry is accepted");
    let top = format!("version = 1\n{entry}");
    assert!(parse_exceptions(&top).is_err(), "an unknown top-level key is accepted");
}

#[test]
fn absolute_or_dot_dot_list_path_is_refused() {
    for file in ["/crates/a/src/b.rs", "C:/crates/a/src/b.rs", "crates/../a/src/b.rs", "..", "crates\\a\\b.rs", ""] {
        let text = format!("[[exception]]\nfile = {file:?}\nreason = \"r\"\napproved = \"operator\"\n");
        assert!(parse_exceptions(&text).is_err(), "{file:?} is accepted");
    }
}

#[test]
fn reason_of_two_lines_or_over_300_characters_is_refused() {
    let long = "x".repeat(REASON_MAX + 1);
    let max = "x".repeat(REASON_MAX);
    let cases = [("one line", true), (max.as_str(), true), (long.as_str(), false), ("two\nlines", false), ("", false)];
    for (reason, ok) in cases {
        let text = format!("[[exception]]\nfile = \"crates/a/src/b.rs\"\nreason = {reason:?}\napproved = \"operator\"\n");
        assert_eq!(parse_exceptions(&text).is_ok(), ok, "reason {reason:?}");
    }
    let no_approval = "[[exception]]\nfile = \"crates/a/src/b.rs\"\nreason = \"r\"\napproved = \"\"\n";
    assert!(parse_exceptions(no_approval).is_err());
}

#[test]
fn opencode_plain_literal_fails() {
    assert_registered("opencode");
    let v = planted("pub fn f() -> &'static str {\n    \"opencode\"\n}\n");
    assert_eq!(render(&v), "crates/planted/src/lib.rs:2:5 \"opencode\"\n");
}

#[test]
fn opencode_in_format_fails() {
    assert_fails("pub fn f() -> String {\n    format!(\"{}\", \"opencode\")\n}\n", "\"opencode\"");
}

#[test]
fn opencode_raw_string_fails() {
    assert_fails("pub fn f() -> &'static str {\n    r#\"opencode\"#\n}\n", "r#\"opencode\"#");
    assert_fails("pub fn f() -> &'static str {\n    r\"opencode\"\n}\n", "r\"opencode\"");
}

#[test]
fn opencode_byte_string_fails() {
    assert_fails("pub fn f() -> &'static [u8] {\n    b\"opencode\"\n}\n", "b\"opencode\"");
    assert_fails("pub fn f() -> &'static [u8] {\n    br\"opencode\"\n}\n", "br\"opencode\"");
}

#[test]
fn opencode_in_item_without_test_cfg_fails() {
    assert_fails("#[cfg(feature = \"test-hooks\")]\npub const CLIENT: &str = \"opencode\";\n", "\"opencode\"");
    assert_fails("pub struct S;\nimpl S {\n    #[cfg(unix)]\n    pub const ID: &'static str = \"opencode\";\n}\n", "\"opencode\"");
}

#[test]
fn opencode_kind_and_display_name_fails() {
    assert_registered("OpenCode");
    assert!(Agent::ALL.iter().any(|a| format!("{a:?}") == "OpenCode" && a.spec().name == "OpenCode"));
    assert_fails("pub fn f() -> &'static str {\n    \"OpenCode\"\n}\n", "\"OpenCode\"");
}

#[test]
fn claudecode_kind_name_fails() {
    assert!(Agent::ALL.iter().any(|a| format!("{a:?}") == "ClaudeCode"));
    assert!(Agent::ALL.iter().all(|a| a.spec().name != "ClaudeCode"));
    assert_fails("pub fn f() -> &'static str {\n    \"ClaudeCode\"\n}\n", "\"ClaudeCode\"");
}

#[test]
fn claude_code_display_name_fails() {
    assert!(Agent::ALL.iter().any(|a| a.spec().name == "Claude Code"));
    assert!(Agent::ALL.iter().all(|a| format!("{a:?}") != "Claude Code"));
    assert_fails("pub fn f() -> &'static str {\n    \"Claude Code\"\n}\n", "\"Claude Code\"");
}

#[test]
fn cfg_any_test_unix_fails() {
    assert_registered("claude-code");
    assert_fails("#[cfg(any(test, unix))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_not_not_test_fails() {
    assert_fails("#[cfg(not(not(test)))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_any_empty_fails() {
    assert_fails("#[cfg(any())]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn cfg_attr_test_fails() {
    assert_fails("#[cfg_attr(test, allow(unused))]\npub fn f() -> &'static str {\n    \"claude-code\"\n}\n", "\"claude-code\"");
}

#[test]
fn name_inside_longer_literal_passes() {
    assert_passes(concat!(
        "pub fn f() {\n    eprintln!(\"zygo claude: …\");\n    let _ = \"Claude attribution\";\n",
        "    let _ = \"opencode \";\n}\n",
    ));
}

#[test]
fn comment_passes() {
    assert_passes("// \"opencode\"\n/* \"claude-code\" /* \"OpenCode\" */ */\npub fn f() {} // \"Claude Code\"\n");
}

#[test]
fn doc_comment_passes() {
    assert_passes(concat!(
        "//!opencode\n",
        "#![doc = \"claude-code\"]\n",
        "///opencode\n",
        "/**Claude Code*/\n",
        "#[doc = \"opencode\"]\n",
        "pub fn f() {\n",
        "    m! {\n",
        "        ///opencode\n",
        "        #[doc = \"OpenCode\"]\n",
        "        fn g() {}\n",
        "    }\n",
        "}\n",
    ));
}

#[test]
fn cfg_test_item_passes() {
    assert_passes(concat!(
        "#[cfg(test)]\n",
        "pub fn f() -> &'static str {\n",
        "    \"opencode\"\n",
        "}\n",
        "#[cfg(test)]\n",
        "mod tests {\n",
        "    const C: &str = \"claude-code\";\n",
        "}\n",
    ));
}

#[test]
fn cfg_all_test_unix_item_passes() {
    assert_passes("#[cfg(all(test, unix))]\nmod tests {\n    const C: &str = \"claude-code\";\n}\n");
}

#[test]
fn cfg_any_test_all_test_unix_item_passes() {
    assert_passes("#[cfg(any(test, all(test, unix)))]\npub fn f() -> &'static str {\n    \"opencode\"\n}\n");
}

#[test]
fn cfg_test_expression_statement_passes() {
    assert_passes(concat!("pub fn f() {\n    #[cfg(test)]\n    g(\"opencode\");\n", "    #[cfg(test)]\n    let _c = \"claude-code\";\n}\n",));
    assert_fails("pub fn f() {\n    #[cfg(unix)]\n    g(\"opencode\");\n}\n", "\"opencode\"");
}

#[test]
fn inner_cfg_test_file_passes() {
    assert_passes("#![cfg(test)]\nconst C: &str = \"opencode\";\n");
    assert_passes("mod m {\n    #![cfg(test)]\n    const C: &str = \"opencode\";\n}\n");
    assert_fails("mod m {\n    #![cfg(unix)]\n    const C: &str = \"opencode\";\n}\n", "\"opencode\"");
}

#[test]
fn out_of_line_cfg_test_mod_file_passes() {
    let file = |p: &str, s: &str| (p.to_string(), s.to_string());
    let files = [
        file("crates/planted/src/lib.rs", "#[cfg(test)]\nmod x;\n#[cfg(test)]\nmod z;\nmod y;\nmod w {\n    #[cfg(test)]\n    mod v;\n}\n"),
        file("crates/planted/src/x.rs", "const C: &str = \"opencode\";\nmod inner;\n"),
        file("crates/planted/src/x/inner.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/z/mod.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/w/v.rs", "const C: &str = \"opencode\";\n"),
        file("crates/planted/src/y.rs", "const C: &str = \"opencode\";\n"),
    ];
    let v = scan(&files, &[]);
    assert_eq!(render(&v), "crates/planted/src/y.rs:1:17 \"opencode\"\n");
}

#[test]
fn exception_item_and_file_and_allowed_folder_are_not_flagged() {
    let source = concat!("pub fn guard() -> &'static str {\n    \"claude\"\n}\n", "pub fn other() -> &'static str {\n    \"claude\"\n}\n",);
    let entry = |item: Option<&str>| Exception {
        file: PLANTED.to_string(),
        item: item.map(String::from),
        reason: "r".to_string(),
        approved: "operator".to_string(),
    };
    let files = [(PLANTED.to_string(), source.to_string())];
    assert_eq!(render(&scan(&files, &[entry(Some("guard"))])), "crates/planted/src/lib.rs:5:5 \"claude\"\n");
    assert!(scan(&files, &[entry(None)]).is_empty());
    let allowed = [("crates/zygo-core/src/client/x.rs".to_string(), source.to_string())];
    assert!(scan(&allowed, &[]).is_empty());
}
