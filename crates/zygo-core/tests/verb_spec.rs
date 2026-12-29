//! The verb data of `VerbSpec` (feature modules design FM§6.7, FM-D9; acceptance item 16): the slash argument hint,
//! the command-file body, the shell fallback of a slow slash form and the raw arguments are fields of the verb's row.
//! The side lists that held them before (`DOWN_SLASH_ARGS`, `MAIL_SLASH_ARGS`, `DOWN_BODY`, `MAIL_BODY`,
//! `NO_SHELL_FORM`) do not exist, and `embedded::files` and `run_verb` compare no verb name.

use std::path::{Path, PathBuf};

use proc_macro2::{Literal, TokenStream, TokenTree};
use syn::spanned::Spanned;
use zygo_core::verbs::{Scope, VerbSpec, VERB_SPECS};

/// The value of `l` when it is a normal or raw string literal.
fn lit_value(l: &Literal) -> Option<String> {
    syn::parse_str::<syn::LitStr>(&l.to_string()).ok().map(|s| s.value())
}

/// The row of `name`.
fn row(name: &str) -> &'static VerbSpec {
    VERB_SPECS.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no row `{name}`"))
}

/// The names of the rows for which `f` is true, in row order.
fn names_where(f: impl Fn(&VerbSpec) -> bool) -> Vec<&'static str> {
    VERB_SPECS.iter().filter(|s| f(s)).map(|s| s.name).collect()
}

/// The `crates` folder of the workspace.
fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("crates folder").to_path_buf()
}

/// Each `.rs` file under `dir`, recursively.
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Each identifier and each string literal value of `ts`, also inside groups.
fn walk(ts: TokenStream, idents: &mut Vec<String>, strings: &mut Vec<String>) {
    for t in ts {
        match t {
            TokenTree::Group(g) => walk(g.stream(), idents, strings),
            TokenTree::Ident(i) => idents.push(i.to_string()),
            TokenTree::Literal(l) => strings.extend(lit_value(&l)),
            TokenTree::Punct(_) => {}
        }
    }
}

/// The token stream of the function `name` in the file `rel` under `crates/` (a free function or one in a module).
fn fn_tokens(rel: &str, name: &str) -> TokenStream {
    let path = crates_dir().join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let file = syn::parse_file(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    fn find(items: &[syn::Item], name: &str) -> Option<proc_macro2::Span> {
        items.iter().find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == name => Some(f.block.span()),
            syn::Item::Mod(m) => m.content.as_ref().and_then(|(_, items)| find(items, name)),
            _ => None,
        })
    }
    let span = find(&file.items, name).unwrap_or_else(|| panic!("{rel}: no function `{name}`"));
    // The body, from `{` to `}`, by the span locations of `proc-macro2` (lines 1-based, columns in chars).
    let (start, end) = (span.start(), span.end());
    let lines: Vec<&str> = text.lines().collect();
    assert!(start.line >= 1 && end.line >= start.line, "{rel}: `{name}` has no span");
    let mut body = String::new();
    for (n, line) in lines.iter().enumerate().take(end.line).skip(start.line - 1) {
        let from = if n + 1 == start.line { start.column } else { 0 };
        let to = if n + 1 == end.line { end.column } else { line.chars().count() };
        body.extend(line.chars().skip(from).take(to - from));
        body.push('\n');
    }
    assert!(body.starts_with('{') && body.trim_end().ends_with('}'), "{rel}: `{name}`: not a block: {body}");
    body.parse().unwrap_or_else(|e| panic!("{rel}: `{name}`: {e:?}"))
}

/// The verb names of `ts`: each string literal whose whole value is the name of a row.
fn verb_names_in(ts: TokenStream) -> Vec<String> {
    let (mut idents, mut strings) = (Vec::new(), Vec::new());
    walk(ts, &mut idents, &mut strings);
    strings.retain(|s| VERB_SPECS.iter().any(|v| v.name == s));
    strings
}

#[test]
fn verbspec_rows_keep_the_names_and_the_order_of_today() {
    let names: Vec<_> = VERB_SPECS.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        [
            "help",
            "status",
            "usage",
            "compact",
            "handoff",
            "results",
            "redaction",
            "guards",
            "units",
            "work",
            "plan",
            "plugins",
            "marketplace",
            "profile",
            "compact-tool",
            "statusline",
            "learn",
            "down",
            "ls",
            "workspace",
            "decision",
            "mail",
            "work-size",
        ]
    );
    assert_eq!(row("down").scope, Scope::None);
}

#[test]
fn verbspec_slash_args_are_some_for_down_and_mail_only() {
    assert_eq!(names_where(|s| s.slash_args.is_some()), ["down", "mail"]);
    assert_eq!(row("down").slash_args, Some("[--now]"));
    assert_eq!(row("mail").slash_args, Some("[ls [<name>]]"));
}

#[test]
fn verbspec_slash_body_is_some_for_down_and_mail_only() {
    assert_eq!(names_where(|s| s.slash_body.is_some()), ["down", "mail"]);
    assert_eq!(
        row("down").slash_body,
        Some("zygo handles /zygo:down before the model sees it. If this text reaches you, /zygo:down did not run: tell the user that it failed. Do not run zygo down in a shell: it stops the workspace of the current folder, not the workspace of this session.\n")
    );
    assert_eq!(
        row("mail").slash_body,
        Some("zygo handles /zygo:mail before the model sees it. If this text reaches you, the arguments are: $ARGUMENTS\nIf they are empty or their first word is ls, run: zygo mail ls $ARGUMENTS (take out that first ls, so that ls is not given twice). For any other first word, do not run zygo: tell the user that /zygo:mail only lists, and that send and read are MCP tools (mail_send and mail_read).\n")
    );
}

#[test]
fn verbspec_shell_fallback_is_false_for_down_and_workspace_only() {
    assert_eq!(names_where(|s| !s.shell_fallback), ["down", "workspace"]);
}

#[test]
fn verbspec_raw_args_is_true_for_decision_only() {
    assert_eq!(names_where(|s| s.raw_args), ["decision"]);
}

#[test]
fn verbspec_no_side_list_item_is_left_in_the_sources() {
    const GONE: [&str; 5] = ["DOWN_SLASH_ARGS", "MAIL_SLASH_ARGS", "DOWN_BODY", "MAIL_BODY", "NO_SHELL_FORM"];
    let mut files = Vec::new();
    for e in std::fs::read_dir(crates_dir()).expect("crates folder").flatten() {
        rust_files(&e.path().join("src"), &mut files);
    }
    assert!(files.len() > 20, "too few source files: {}", files.len());
    let mut found = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let ts: TokenStream = text.parse().unwrap_or_else(|e| panic!("{}: {e:?}", f.display()));
        let (mut idents, mut strings) = (Vec::new(), Vec::new());
        walk(ts, &mut idents, &mut strings);
        for i in idents.iter().filter(|i| GONE.contains(&i.as_str())) {
            found.push(format!("{}: {i}", f.display()));
        }
    }
    assert!(found.is_empty(), "side list items left: {found:#?}");
}

#[test]
fn verbspec_embedded_files_compares_no_verb_name() {
    let names = verb_names_in(fn_tokens("zygo-plugins/src/embedded.rs", "files"));
    assert!(names.is_empty(), "verb names in `embedded::files`: {names:?}");
}

#[test]
fn verbspec_run_verb_compares_no_verb_name() {
    let names = verb_names_in(fn_tokens("zygo/src/cmd/mod.rs", "run_verb"));
    assert!(names.is_empty(), "verb names in `run_verb`: {names:?}");
}

#[test]
fn handoff_is_shell_only() {
    assert!(!row("handoff").slash_command);
    assert!(VERB_SPECS.iter().filter(|v| v.name != "handoff").all(|v| v.slash_command));
}
