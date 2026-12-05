//! The `compile_fail` doc-tests on `Agent` and their twins (K§6.1.1, K§11 item 25). Stable rustdoc does not check
//! the error code of a `compile_fail` block, so this test is the spec of these 8 blocks: it pins each one in full, its
//! exact info string (the text after the opening fence) and its exact body, as literals below. The 8 blocks are the
//! last 8 code blocks of the `Agent` doc comment, in pair order, each refused block followed by its twin with only
//! prose between them; every earlier block of the doc comment is plain. In each pair the two bodies differ only in
//! the refused construct.
//!
//! A fence form that this test does not accept fails it, also where rustdoc would read the same test: a `rust,`
//! prefix, an extra mark (`ignore`, `no_run`), a four-backtick or a tilde fence, a closing fence with trailing text.
//! That is intended: a change to one of these blocks is a change to this file. In the doc region the test also
//! refuses each line that rustdoc can read differently from this text: an attribute line other than the
//! `#[derive(Clone, Copy)]` line above `pub struct Agent(Kind);` (a `cfg_attr` doc attribute adds doc text), an HTML
//! comment (`<!--`, `-->`), and a fence-like line that is not one of the pinned fence lines (an indented fence).
//!
//! This test reads text; rustdoc is the only source of truth for which blocks run. A doc-comment edit that rustdoc
//! reads differently from this text check, in a way this test does not refuse, is caught by the rustdoc count in
//! CC-14's Acceptance at the node (4 `compile fail` and 5 plain doc-tests on `client::Agent`), and after that only by
//! the review gate and by CI at delivery, which runs the doc-tests (K§11 item 25).
//!
//! The doc comment of `Module` (`src/module/mod.rs`, `pub struct Module(Kind);`) holds the same four pairs (HC§6.11,
//! HC§11 item 12). This test pins them too, by the same rules, as `MODULE_BLOCKS`.

use std::path::Path;

/// One pinned block: its info string and its body lines (each without the `/// ` prefix).
struct Pinned {
    info: &'static str,
    body: &'static [&'static str],
}

/// The 8 blocks, in order: for each refused construct the `compile_fail` block, then its twin.
const BLOCKS: [Pinned; 8] = [
    // Pair 1: a variant path.
    Pinned { info: "compile_fail,E0599", body: &["use zygo_core::Agent;", "", "let _ = Agent::OpenCode;"] },
    Pinned { info: "", body: &["use zygo_core::Agent;", "", "let _ = Agent::ALL[1];"] },
    // Pair 2: a read of the field.
    Pinned {
        info: "compile_fail,E0616",
        body: &[
            "use zygo_core::Agent;",
            "",
            "fn is_any(a: Agent) -> bool {",
            "    match a.0 {",
            "        _ => true,",
            "    }",
            "}",
            "",
            "let _ = is_any(Agent::DEFAULT);",
        ],
    },
    Pinned {
        info: "",
        body: &[
            "use zygo_core::Agent;",
            "",
            "fn is_any(a: Agent) -> bool {",
            "    match a {",
            "        _ => true,",
            "    }",
            "}",
            "",
            "let _ = is_any(Agent::DEFAULT);",
        ],
    },
    // Pair 3: a construction.
    Pinned {
        info: "compile_fail,E0423",
        body: &["use zygo_core::Agent;", "", "fn any<T>() -> T {", "    unreachable!()", "}", "", "fn _make() -> Agent {", "    Agent(any())", "}"],
    },
    Pinned {
        info: "",
        body: &["use zygo_core::Agent;", "", "fn any<T>() -> T {", "    unreachable!()", "}", "", "fn _make() -> Agent {", "    any()", "}"],
    },
    // Pair 4: a constant of type `Agent` used as a pattern.
    Pinned {
        info: "compile_fail",
        body: &[
            "use zygo_core::Agent;",
            "",
            "const X: Agent = Agent::ALL[1];",
            "",
            "fn which(c: Agent) -> u8 {",
            "    match c {",
            "        Agent::DEFAULT => 0,",
            "        X => 1,",
            "        _ => 2,",
            "    }",
            "}",
            "",
            "let _ = which(Agent::DEFAULT);",
        ],
    },
    Pinned {
        info: "",
        body: &[
            "use zygo_core::Agent;",
            "",
            "const X: Agent = Agent::ALL[1];",
            "",
            "fn which(c: Agent) -> u8 {",
            "    match c {",
            "        c if c == Agent::DEFAULT => 0,",
            "        c if c == X => 1,",
            "        _ => 2,",
            "    }",
            "}",
            "",
            "let _ = which(Agent::DEFAULT);",
        ],
    },
];

/// For each pair, the lines of the refused block that its twin replaces: the refused construct.
const REFUSED: [&[&str]; 4] =
    [&["let _ = Agent::OpenCode;"], &["    match a.0 {"], &["    Agent(any())"], &["        Agent::DEFAULT => 0,", "        X => 1,"]];

/// The item line that the doc comment is on.
const ITEM: &str = "pub struct Agent(Kind);";

/// The 8 blocks of the `Module` doc comment (HC§6.11), in the order and form of `BLOCKS`.
const MODULE_BLOCKS: [Pinned; 8] = [
    // Pair 1: a variant path.
    Pinned { info: "compile_fail,E0599", body: &["use zygo_core::module::Module;", "", "let _ = Module::Mail;"] },
    Pinned { info: "", body: &["use zygo_core::module::Module;", "", "let _ = Module::ALL[2];"] },
    // Pair 2: a read of the field.
    Pinned {
        info: "compile_fail,E0616",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "fn is_any(m: Module) -> bool {",
            "    match m.0 {",
            "        _ => true,",
            "    }",
            "}",
            "",
            "let _ = is_any(Module::ALL[0]);",
        ],
    },
    Pinned {
        info: "",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "fn is_any(m: Module) -> bool {",
            "    match m {",
            "        _ => true,",
            "    }",
            "}",
            "",
            "let _ = is_any(Module::ALL[0]);",
        ],
    },
    // Pair 3: a construction.
    Pinned {
        info: "compile_fail,E0423",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "fn any<T>() -> T {",
            "    unreachable!()",
            "}",
            "",
            "fn _make() -> Module {",
            "    Module(any())",
            "}",
        ],
    },
    Pinned {
        info: "",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "fn any<T>() -> T {",
            "    unreachable!()",
            "}",
            "",
            "fn _make() -> Module {",
            "    any()",
            "}",
        ],
    },
    // Pair 4: a constant of type `Module` used as a pattern.
    Pinned {
        info: "compile_fail",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "const B: Module = Module::ALL[0];",
            "const X: Module = Module::ALL[1];",
            "",
            "fn which(m: Module) -> u8 {",
            "    match m {",
            "        B => 0,",
            "        X => 1,",
            "        _ => 2,",
            "    }",
            "}",
            "",
            "let _ = which(Module::ALL[0]);",
        ],
    },
    Pinned {
        info: "",
        body: &[
            "use zygo_core::module::Module;",
            "",
            "const B: Module = Module::ALL[0];",
            "const X: Module = Module::ALL[1];",
            "",
            "fn which(m: Module) -> u8 {",
            "    match m {",
            "        m if m == B => 0,",
            "        m if m == X => 1,",
            "        _ => 2,",
            "    }",
            "}",
            "",
            "let _ = which(Module::ALL[0]);",
        ],
    },
];

/// For each pair of `MODULE_BLOCKS`, the refused construct.
const MODULE_REFUSED: [&[&str]; 4] =
    [&["let _ = Module::Mail;"], &["    match m.0 {"], &["    Module(any())"], &["        B => 0,", "        X => 1,"]];

/// The item line of the `Module` doc comment.
const MODULE_ITEM: &str = "pub struct Module(Kind);";

struct Block {
    /// The text after the opening fence (`compile_fail,E0599`, or empty for a plain block).
    info: String,
    /// The source line of the opening fence (1-based).
    line: usize,
    /// The code lines, without the `/// ` prefix.
    code: Vec<String>,
}

fn source() -> String {
    read_src("src/client/mod.rs")
}

/// The source of `Module` (HC§6.11).
fn module_source() -> String {
    read_src("src/module/mod.rs")
}

fn read_src(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The one attribute line accepted in the doc region, directly above the item.
const DERIVE: &str = "#[derive(Clone, Copy)]";

/// The fence lines that the doc region may hold: the opening fence of each pinned block (the plain one is also the
/// opening fence of the first block) and the closing fence.
const FENCES: [&str; 5] = ["/// ```compile_fail,E0599", "/// ```compile_fail,E0616", "/// ```compile_fail,E0423", "/// ```compile_fail", "/// ```"];

/// The lines of the doc comment on the item line `item_line` (`ITEM` for `Agent`, `MODULE_ITEM` for `Module`), each
/// as (1-based source line, text after `///` and one space).
///
/// The doc region runs from the item up past each `///` line, blank line, plain `//` comment and attribute line
/// above it. The line directly above the item must be `#[derive(Clone, Copy)]`, and the region holds no other
/// attribute line: rustdoc reads a `cfg_attr` doc attribute or a `#[doc = …]` as doc text that this test would not
/// see. The region holds no `<!--` or `-->` (an HTML comment hides a block from rustdoc), and each line whose text
/// after `///` starts with optional spaces and then three backticks or tildes is one of `FENCES` (an indented fence
/// opens a block for rustdoc but not for this test).
fn item_doc(source: &str, item_line: &str) -> Result<Vec<(usize, String)>, String> {
    let lines: Vec<&str> = source.lines().collect();
    let items: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] == item_line).collect();
    let [item] = items[..] else {
        return Err(format!("`{item_line}` is found {} times, not once", items.len()));
    };
    if item == 0 || lines[item - 1] != DERIVE {
        return Err(format!("the line above `{item_line}` is not `{DERIVE}`"));
    }
    let mut doc = Vec::new();
    for i in (0..item - 1).rev() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[") || trimmed.starts_with("#![") {
            return Err(format!("line {}: the attribute line `{line}` in the doc region is not accepted", i + 1));
        }
        if line.starts_with("///") && !line.starts_with("////") {
            let raw = &line["///".len()..];
            if raw.contains("<!--") || raw.contains("-->") {
                return Err(format!("line {}: `<!--` or `-->` in the doc region is not accepted", i + 1));
            }
            let lead = raw.trim_start();
            if (lead.starts_with("```") || lead.starts_with("~~~")) && !FENCES.contains(&line) {
                return Err(format!("line {}: the fence line `{line}` is not one of the pinned fence lines", i + 1));
            }
            doc.push((i + 1, raw.strip_prefix(' ').unwrap_or(raw).to_string()));
        } else if !(trimmed.is_empty() || trimmed.starts_with("//")) {
            break;
        }
    }
    if doc.is_empty() {
        return Err(format!("`{item_line}` has no doc comment"));
    }
    doc.reverse();
    Ok(doc)
}

/// The fenced code blocks of the doc comment, in order. Only a fence of three backticks is a fence; a tilde fence
/// is refused.
fn blocks(doc: &[(usize, String)]) -> Result<Vec<Block>, String> {
    let mut out = Vec::new();
    let mut open: Option<Block> = None;
    for (line, text) in doc {
        if text.starts_with("~~~") {
            return Err(format!("line {line}: a tilde fence is not accepted"));
        }
        match open.take() {
            None => {
                if let Some(info) = text.strip_prefix("```") {
                    open = Some(Block { info: info.to_string(), line: *line, code: Vec::new() });
                }
            }
            Some(mut block) => {
                if text == "```" {
                    out.push(block);
                } else {
                    block.code.push(text.clone());
                    open = Some(block);
                }
            }
        }
    }
    match open {
        Some(block) => Err(format!("the block at line {} is not closed", block.line)),
        None => Ok(out),
    }
}

/// The name of pinned block `i`: `pair 2 refused` or `pair 2 twin`.
fn name(i: usize) -> String {
    format!("pair {} {}", i / 2 + 1, if i % 2 == 0 { "refused" } else { "twin" })
}

/// Checks the 8 pinned blocks of the `Agent` doc comment in `source`.
fn check(source: &str) -> Result<(), String> {
    check_pinned(source, ITEM, &BLOCKS)
}

/// Checks the 8 pinned blocks of the `Module` doc comment in `source` (HC§6.11).
fn check_module(source: &str) -> Result<(), String> {
    check_pinned(source, MODULE_ITEM, &MODULE_BLOCKS)
}

/// Checks `pinned` against the last blocks of the doc comment on `item_line` in `source`.
fn check_pinned(source: &str, item_line: &str, pinned: &[Pinned; 8]) -> Result<(), String> {
    let blocks = blocks(&item_doc(source, item_line)?)?;
    let Some(first) = blocks.len().checked_sub(pinned.len()) else {
        return Err(format!("{} blocks, fewer than {}", blocks.len(), pinned.len()));
    };
    for block in &blocks[..first] {
        if !block.info.is_empty() {
            return Err(format!("the block at line {} is `{}`, but each block before the pairs is plain", block.line, block.info));
        }
    }
    for (i, (block, want)) in blocks[first..].iter().zip(pinned.iter()).enumerate() {
        if block.info != want.info {
            return Err(format!("{} (line {}): info `{}`, not `{}`", name(i), block.line, block.info, want.info));
        }
        if block.code != want.body {
            return Err(format!("{} (line {}): body {:?}, not {:?}", name(i), block.line, block.code, want.body));
        }
    }
    Ok(())
}

/// The pinned bodies of each pair differ only in the refused construct.
#[test]
fn each_pinned_pair_differs_only_in_its_refused_lines() {
    for (p, pair) in BLOCKS.chunks(2).enumerate() {
        let [refused, twin] = pair else { unreachable!() };
        assert_eq!(refused.body.len(), twin.body.len(), "pair {}", p + 1);
        let differ: Vec<&str> = refused.body.iter().zip(twin.body).filter(|(a, b)| a != b).map(|(a, _)| *a).collect();
        assert_eq!(differ, REFUSED[p], "pair {}", p + 1);
        assert!(refused.info.starts_with("compile_fail"), "pair {}", p + 1);
        assert_eq!(twin.info, "", "pair {}", p + 1);
    }
}

#[test]
fn each_compile_fail_block_and_its_twin_are_as_pinned() {
    if let Err(e) = check(&source()) {
        panic!("{e}");
    }
}

/// `source` with the first line equal to `from` replaced by `to`.
fn with_line(source: &str, from: &str, to: &str) -> String {
    let changed = source.replacen(&format!("\n{from}\n"), &format!("\n{to}\n"), 1);
    assert_ne!(changed, source, "{from}");
    changed
}

#[test]
fn a_changed_line_outside_the_refused_construct_is_found() {
    // The first occurrence is in the `compile_fail` block; its twin holds the second.
    let changed = with_line(&source(), "/// let _ = which(Agent::DEFAULT);", "/// let _ = which(Agent::DEFAUL);");
    let e = check(&changed).unwrap_err();
    assert!(e.starts_with("pair 4 refused "), "{e}");
}

#[test]
fn a_removed_twin_is_found() {
    let source = source();
    let lines: Vec<&str> = source.lines().collect();
    let twin_line = lines.iter().position(|l| *l == "/// let _ = Agent::ALL[1];").expect("the twin of pair 1");
    let open = (0..twin_line).rev().find(|&i| lines[i].starts_with("/// ```")).unwrap();
    let close = (twin_line..lines.len()).find(|&i| lines[i] == "/// ```").unwrap();
    let removed: Vec<&str> = lines[..open].iter().chain(&lines[close + 1..]).copied().collect();
    assert!(check(&removed.join("\n")).is_err());
}

#[test]
fn an_extra_mark_on_a_compile_fail_block_is_found() {
    let changed = with_line(&source(), "/// ```compile_fail,E0599", "/// ```compile_fail,E0599,ignore");
    let e = check(&changed).unwrap_err();
    assert!(e.contains("`/// ```compile_fail,E0599,ignore`"), "{e}");
}

#[test]
fn a_misspelt_compile_fail_mark_is_found() {
    let changed = with_line(&source(), "/// ```compile_fail,E0599", "/// ```compile_fail_,E0599");
    let e = check(&changed).unwrap_err();
    assert!(e.contains("`/// ```compile_fail_,E0599`"), "{e}");
}

#[test]
fn a_local_agent_in_both_blocks_of_a_pair_is_found() {
    let source = source();
    let mut lines: Vec<String> = source.lines().map(str::to_string).collect();
    let open = lines.iter().position(|l| l == "/// ```compile_fail,E0599").expect("pair 1");
    let uses: Vec<usize> = (open..lines.len()).filter(|&i| lines[i] == "/// use zygo_core::Agent;").take(2).collect();
    assert_eq!(uses.len(), 2);
    for i in uses {
        lines[i] = "/// struct Agent; impl Agent { const ALL: [u8; 2] = [0, 0]; }".to_string();
    }
    let e = check(&lines.join("\n")).unwrap_err();
    assert!(e.starts_with("pair 1 refused "), "{e}");
}

/// `source` with `new` inserted as a line before the first line equal to `before`.
fn with_line_before(source: &str, before: &str, new: &str) -> String {
    let changed = source.replacen(&format!("\n{before}\n"), &format!("\n{new}\n{before}\n"), 1);
    assert_ne!(changed, source, "{before}");
    changed
}

#[test]
fn a_cfg_attr_doc_attribute_in_the_doc_region_is_found() {
    let changed = with_line_before(&source(), "/// ```compile_fail,E0599", "#[cfg_attr(all(), doc = \"<!--\")]");
    let e = check(&changed).unwrap_err();
    assert!(e.contains("attribute"), "{e}");
}

#[test]
fn an_html_comment_in_the_doc_region_is_found() {
    let changed = with_line_before(&source(), "/// ```compile_fail", "/// <!--");
    let e = check(&changed).unwrap_err();
    assert!(e.contains("<!--"), "{e}");
}

#[test]
fn an_indented_fence_in_the_doc_region_is_found() {
    let changed = with_line_before(&source(), "/// ```compile_fail", "///  ```text");
    let e = check(&changed).unwrap_err();
    assert!(e.contains("fence"), "{e}");
}

// The `Module` doc comment (HC§6.11): the same four pairs, pinned by the same rules.

#[test]
fn module_each_pinned_pair_differs_only_in_its_refused_lines() {
    for (p, pair) in MODULE_BLOCKS.chunks(2).enumerate() {
        let [refused, twin] = pair else { unreachable!() };
        assert_eq!(refused.body.len(), twin.body.len(), "pair {}", p + 1);
        let differ: Vec<&str> = refused.body.iter().zip(twin.body).filter(|(a, b)| a != b).map(|(a, _)| *a).collect();
        assert_eq!(differ, MODULE_REFUSED[p], "pair {}", p + 1);
        assert_eq!(refused.info, BLOCKS[2 * p].info, "pair {}: the mark of the `Agent` pair", p + 1);
        assert_eq!(twin.info, "", "pair {}", p + 1);
    }
}

#[test]
fn module_each_compile_fail_block_and_its_twin_are_as_pinned() {
    if let Err(e) = check_module(&module_source()) {
        panic!("{e}");
    }
}

#[test]
fn module_a_changed_line_outside_the_refused_construct_is_found() {
    // The first occurrence after the first plain block is in the `compile_fail` block of pair 2.
    let changed = with_line(&module_source(), "/// fn is_any(m: Module) -> bool {", "/// fn is_any(m: Module) -> u8 {");
    let e = check_module(&changed).unwrap_err();
    assert!(e.starts_with("pair 2 refused "), "{e}");
}

#[test]
fn module_a_changed_mark_is_found() {
    let changed = with_line(&module_source(), "/// ```compile_fail,E0423", "/// ```compile_fail,E0423,ignore");
    let e = check_module(&changed).unwrap_err();
    assert!(e.contains("`/// ```compile_fail,E0423,ignore`"), "{e}");
}

#[test]
fn module_a_removed_twin_is_found() {
    let source = module_source();
    let lines: Vec<&str> = source.lines().collect();
    let twin_line = lines.iter().position(|l| *l == "/// let _ = Module::ALL[2];").expect("the twin of pair 1");
    let open = (0..twin_line).rev().find(|&i| lines[i].starts_with("/// ```")).unwrap();
    let close = (twin_line..lines.len()).find(|&i| lines[i] == "/// ```").unwrap();
    let removed: Vec<&str> = lines[..open].iter().chain(&lines[close + 1..]).copied().collect();
    assert!(check_module(&removed.join("\n")).is_err());
}

#[test]
fn module_an_attribute_in_the_doc_region_is_found() {
    let changed = with_line_before(&module_source(), "/// ```compile_fail,E0599", "#[cfg_attr(all(), doc = \"<!--\")]");
    let e = check_module(&changed).unwrap_err();
    assert!(e.contains("attribute"), "{e}");
}
