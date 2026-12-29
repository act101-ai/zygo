//! The module boundary check (HC§6.11, HC§6.7 rule 4, HC§11 items 15 and 16): no string literal outside the
//! module registry and the MCP tool folder has a whole value that equals a registered tool name.
//!
//! The registered names are read from the registry at test time: each declared tool name of each module, and, for
//! each client of `Agent::ALL`, the model-visible form of that name for the server name `tools::SERVER` (for example
//! `mcp__zygo__work_begin`). Hook names, verb names, module ids and toggle keys are not scanned (HC-D14). The scan is
//! the scan of `client_boundary` (`boundary_scan`): the walk, the test-only rule and the list input rules. The
//! exceptions are `docs/conformance/module-boundary-exceptions.toml`.

mod boundary_scan;

use std::collections::BTreeSet;

use boundary_scan::{parse_exceptions, render, tree, Exception, Violation, REASON_MAX};
use zygo_core::module::{declared, tools, Contribution, PLUGIN_TOOLS};
use zygo_core::Agent;

/// The folders whose files may hold a registered tool name (HC§6.11).
const ALLOWED: [&str; 2] = ["crates/zygo-core/src/module/", "crates/zygo-mcp/src/tools/"];

/// The exception list, relative to the workspace root.
const LIST: &str = "docs/conformance/module-boundary-exceptions.toml";

/// The exception sites of HC§6.11 (file, item, reason): `compact` and `handoff` also name verbs or launch options.
/// The help.rs site is gone since 2026-12-01 (FM-12, D44); the cmd/mod.rs site too (FM-13: the dispatch finds a verb
/// by the name of the parsed subcommand); the four status line style sites too (SL-2: the styles are removed). The
/// statusline.rs site is new since 2026-12-02 (SL-7: the first word of a removed style gives the line of SL§6.2). The
/// session_start.rs site was new on 2026-12-03 (L§6.12) and is gone since 2026-12-10 (the lead edit count is removed).
const SITES: [(&str, &str, &str); 8] = [
    ("crates/zygo-core/src/verbs.rs", "SPECS", "the verb name"),
    ("crates/zygo/src/cmd/client/agy.rs", "resume_flags", "the launch option name"),
    ("crates/zygo/src/cmd/client/claude_code.rs", "resume_flags", "the launch option name"),
    ("crates/zygo/src/cmd/client/opencode.rs", "resume_flags", "the launch option name"),
    ("crates/zygo/src/cmd/compact.rs", "run", "the verb name"),
    ("crates/zygo/src/cmd/statusline.rs", "STYLES", "the removed status line style name"),
    ("crates/zygo-proxy/src/client.rs", "set_compact", "the proxy route segment"),
    ("crates/zygo-proxy/src/client.rs", "clear_compact", "the proxy route segment"),
];

/// The registered tool names: each declared tool name and each tool of the default set that moved out of a module
/// (`PLUGIN_TOOLS`, plugin host design PH§6.13: the core still names those tools, for example `tools::COMPACT`).
fn registered_tools() -> Vec<&'static str> {
    let mut tools = declared(Contribution::Tool);
    tools.extend(PLUGIN_TOOLS.iter().map(|(t, _)| *t).filter(|t| !tools.contains(t)).collect::<Vec<_>>());
    tools
}

/// The registered names: each registered tool name, and its model-visible form for each client (HC§6.11).
fn registered_names() -> BTreeSet<String> {
    let declared = registered_tools();
    let mut names: BTreeSet<String> = declared.iter().map(|t| t.to_string()).collect();
    for a in Agent::ALL {
        for t in &declared {
            let model_name = (a.spec().mcp_tool)(tools::SERVER, t);
            if !model_name.is_empty() {
                names.insert(model_name);
            }
        }
    }
    names
}

fn scan(files: &[(String, String)], exceptions: &[Exception]) -> Vec<Violation> {
    boundary_scan::scan(files, exceptions, &registered_names(), &ALLOWED)
}

fn the_list() -> Vec<Exception> {
    boundary_scan::read_list(LIST)
}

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

/// The tree with `source` planted at `path`, scanned with the list.
fn tree_with(path: &str, source: &str) -> Vec<Violation> {
    let mut files = tree();
    files.push((path.to_string(), source.to_string()));
    scan(&files, &the_list())
}

/// One list entry whose `file` and `reason` are given; the other keys are valid.
fn entry(file: &str, reason: &str) -> String {
    format!("[[exception]]\nfile = {file:?}\nitem = \"f\"\nreason = {reason:?}\napproved = \"HC§6.11\"\n")
}

// Item 15.

#[test]
fn tree_passes_with_the_list() {
    let files = tree();
    let list = the_list();
    for e in &list {
        assert!(files.iter().any(|(p, _)| *p == e.file), "{LIST}: {} is not a scanned file", e.file);
    }
    let v = scan(&files, &list);
    assert!(v.is_empty(), "tool names outside the module registry (HC§6.11):\n{}", render(&v));
}

#[test]
fn tree_without_the_list_fails_on_the_exception_sites_only() {
    let files = tree();
    let list = the_list();
    let got: Vec<(&str, &str, &str)> = list.iter().map(|e| (e.file.as_str(), e.item.as_deref().unwrap_or(""), e.reason.as_str())).collect();
    assert_eq!(got, SITES, "{LIST} is not the eight entries of HC§6.11");

    let v = scan(&files, &[]);
    let mut files_hit: Vec<&str> = v.iter().map(|v| v.file.as_str()).collect();
    let mut sites: Vec<&str> = SITES.iter().map(|s| s.0).collect();
    sites.extend(["crates/zygo-core/src/verbs.rs", "crates/zygo/src/cmd/client/claude_code.rs"]);
    files_hit.sort();
    sites.sort();
    assert_eq!(files_hit, sites, "the violations with no list are not the expected sites:\n{}", render(&v));
    for violation in &v {
        let handoff_site = matches!(violation.file.as_str(), "crates/zygo-core/src/verbs.rs" | "crates/zygo/src/cmd/client/claude_code.rs");
        assert!(violation.literal == "\"compact\"" || (handoff_site && violation.literal == "\"handoff\""), "unexpected violation:\n{}", render(&v));
    }
    assert_eq!(v.iter().filter(|v| v.literal == "\"handoff\"").count(), 2, "{}", render(&v));

    // Two entries each cover both verb or launch option names; the others cover one literal.
    // An entry can allow a literal only in its own file, so only the files that the list names are scanned here.
    let listed: Vec<(String, String)> = files.iter().filter(|(p, _)| list.iter().any(|e| e.file == *p)).cloned().collect();
    for (i, e) in list.iter().enumerate() {
        let rest: Vec<Exception> = list.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, e)| e.clone()).collect();
        let v = scan(&listed, &rest);
        let expected = if matches!(e.file.as_str(), "crates/zygo-core/src/verbs.rs" | "crates/zygo/src/cmd/client/claude_code.rs") { 2 } else { 1 };
        assert!(v.len() == expected && v.iter().all(|v| v.file == e.file), "the list less {} {:?}:\n{}", e.file, e.item, render(&v));
    }
}

// Item 16.

#[test]
fn registered_names_are_the_tools_and_their_model_visible_forms() {
    let names = registered_names();
    for n in [tools::COMPACT, tools::WORK_BEGIN, tools::WORK_VERDICT, "mcp__zygo__work_begin", "zygo_work_begin"] {
        assert!(names.contains(n), "{n:?} is not a registered name: {names:?}");
    }
    // Each declared name and, for each client, its model-visible form are in the set. Two clients with the same form
    // give one name, so the size of the set is not checked.
    let declared = registered_tools();
    let mut want: BTreeSet<String> = declared.iter().map(|t| t.to_string()).collect();
    for a in Agent::ALL {
        want.extend(declared.iter().map(|t| (a.spec().mcp_tool)(tools::SERVER, t)).filter(|n| !n.is_empty()));
    }
    let missing: Vec<&String> = want.iter().filter(|n| !names.contains(*n)).collect();
    assert!(missing.is_empty(), "not registered: {missing:?}");
}

#[test]
fn planted_work_begin_outside_the_allowed_folders_fails() {
    let v = tree_with("crates/zygo-work/src/planted.rs", "pub fn tool() -> &'static str {\n    \"work_begin\"\n}\n");
    assert_eq!(render(&v), "crates/zygo-work/src/planted.rs:2:5 \"work_begin\"\n");
}

#[test]
fn planted_model_visible_name_outside_the_allowed_folders_fails() {
    let v = tree_with("crates/zygo-launch/src/planted.rs", "pub const M: &str = \"mcp__zygo__work_begin\";\n");
    assert_eq!(render(&v), "crates/zygo-launch/src/planted.rs:1:21 \"mcp__zygo__work_begin\"\n");
    assert_fails("pub const M: &str = \"zygo_work_verdict\";\n", "\"zygo_work_verdict\"");
}

#[test]
fn raw_and_byte_string_with_a_whole_name_fail() {
    assert_fails("pub fn f() -> &'static str {\n    r#\"work_begin\"#\n}\n", "r#\"work_begin\"#");
    assert_fails("pub fn f() -> &'static [u8] {\n    b\"compact\"\n}\n", "b\"compact\"");
}

#[test]
fn name_inside_longer_literal_passes() {
    assert_passes(concat!(
        "pub fn f() {\n",
        "    eprintln!(\"call work_begin first\");\n",
        "    let _ = \"work_begin \";\n",
        "    let _ = \"mcp__zygo__work_begin_x\";\n",
        "    let _ = \"__compact\";\n",
        "}\n",
    ));
}

#[test]
fn cfg_test_literal_passes() {
    assert_passes("#[cfg(test)]\nmod tests {\n    const T: &str = \"work_begin\";\n    const M: &str = \"mcp__zygo__compact\";\n}\n");
}

#[test]
fn allowed_folders_pass_and_a_client_folder_does_not() {
    let source = "pub const T: &str = \"work_begin\";\n".to_string();
    for folder in ALLOWED {
        let file = format!("{folder}planted.rs");
        assert!(scan(&[(file.clone(), source.clone())], &[]).is_empty(), "{file}");
    }
    let client = "crates/zygo-core/src/client/planted.rs".to_string();
    assert_eq!(render(&scan(&[(client, source)], &[])), "crates/zygo-core/src/client/planted.rs:1:21 \"work_begin\"\n");
}

#[test]
fn hook_verb_and_module_names_are_not_scanned() {
    // HC-D14: `work` (a hook), `units` (a verb), `work_units` (a module id and a toggle key).
    assert_passes("pub const H: &str = \"work\";\npub const V: &str = \"units\";\npub const K: &str = \"work_units\";\n");
}

// HC§6.13 hostile input (2): the list input rules, one test for each refused input.

#[test]
fn list_unknown_key_is_refused() {
    let ok = entry("crates/a/src/b.rs", "r");
    assert!(parse_exceptions(&ok).is_ok());
    assert!(parse_exceptions(&format!("{ok}scope = \"file\"\n")).is_err(), "an unknown key in an entry is accepted");
    assert!(parse_exceptions(&format!("version = 1\n{ok}")).is_err(), "an unknown top-level key is accepted");
}

#[test]
fn list_absolute_path_is_refused() {
    for file in ["/crates/a/src/b.rs", "C:/crates/a/src/b.rs", "\\crates\\a\\src\\b.rs"] {
        assert!(parse_exceptions(&entry(file, "r")).is_err(), "{file:?} is accepted");
    }
}

#[test]
fn list_dot_dot_part_is_refused() {
    for file in ["crates/../a/src/b.rs", "..", "crates/a/src/.."] {
        assert!(parse_exceptions(&entry(file, "r")).is_err(), "{file:?} is accepted");
    }
}

#[test]
fn list_empty_reason_is_refused() {
    for reason in ["", "   "] {
        assert!(parse_exceptions(&entry("crates/a/src/b.rs", reason)).is_err(), "reason {reason:?} is accepted");
    }
}

#[test]
fn list_reason_over_300_characters_is_refused() {
    assert!(parse_exceptions(&entry("crates/a/src/b.rs", &"x".repeat(REASON_MAX))).is_ok());
    assert!(parse_exceptions(&entry("crates/a/src/b.rs", &"x".repeat(REASON_MAX + 1))).is_err());
}
