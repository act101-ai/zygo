//! The close of the feature migration (feature-modules-design FM§6.1, FM§13 items 32 and 33, FM-G1, FM-G2, FM-G5).
//!
//! `module_all_and_each_row_equal_the_table` compares `Module::ALL` and each declaration of the ten modules with the
//! table of FM§6.1, which this file holds as a literal. A node that adds, moves or removes a declaration also changes
//! this literal, and runs this target.
//!
//! `no_module_toggle_is_read_by_a_field` reads the five sites of FM§6.1 item 2, the `view.mail` reads of
//! `crates/zygo-hooks/src/workspace.rs` (item 33) and the four proxy sites of item 3. The sources are read at run
//! time with `read_to_string` and are not embedded at compile time, so they are not fixtures of the test-edit check. The
//! detector works on `proc_macro2` tokens, not on types: it finds a `.key` field read in any form, also in macro
//! arguments, but it does not find a read through a destructuring pattern (`let SessionView { results, .. } = v`) or
//! through a field under another name. The behavior tests of FM-27, FM-28 and FM-29 cover each site at run time.
//!
//! Other reads of a module toggle by a field exist outside the five sites. Each is kept by its section, and this
//! test does not check them:
//! - `crates/zygo-mcp/src/tool.rs` `McpCtx::resolve_with` (FM§6.4).
//! - `crates/zygo-config/src/layers.rs` `Merged::with_overrides` (FM§6.3, the session override layer).
//! - `crates/zygo/src/cmd/verbs.rs` `with_session` (`Overrides { results: o.results, .. }`,
//!   `Overrides { work_units: o.work_units, .. }`): it gives each session setting alone to `Merged::with_overrides`.
//!   FM§6.3 keeps `Merged::with_overrides` by name; it does not name `with_session`, which is kept with it.
//!
//! The writes of `Setting::apply` in `crates/zygo/src/cmd/verbs.rs` (`o.results = ..`, `o.work_units = ..`) are
//! writes, not reads, and are outside this list.
//! - `crates/zygo-mcp/src/tools/workspace_down.rs` `tools` and `crates/zygo-mcp/src/tools/mail.rs` `gate`
//!   (FM§6.4, FM-D18: the gate code that stays).
//!
//! The launcher site (`crates/zygo-launch/src/launcher.rs`) is closed by FM-2: a loop over `Module::ALL`.

use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use zygo_core::module::{declared, owner, Contribution, Module, Toggle};

/// The names of a cell of FM§6.1 whose row is not built or is `DROPPED`: (module, kind, name, cause). The test takes
/// them out of the cell. At the parent each row is built: P5-1 (SL-1), P5-5 (SL-8, `preview`), P5-7 (SL-12, SL-13),
/// P5-8 (SL-14), P5-41 (LQ-1, LQ-2). A row that is built later removes its line here.
const NOT_BUILT: &[(&str, Contribution, &str, &str)] = &[];

/// The reads of a module toggle by a field that a node kept by premise PF3 (FM§11): (site file, key, node).
/// FM-12 (D41), FM-17 (D48), FM-27, FM-28 and FM-29 kept none.
const KEPT: &[(&str, &str, &str)] = &[];

/// The eight kinds of the table of FM§6.1, in its column order.
const KINDS: [Contribution; 8] = [
    Contribution::Tool,
    Contribution::Hook,
    Contribution::Verb,
    Contribution::Sentence,
    Contribution::Guard,
    Contribution::DoctorCheck,
    Contribution::ConfigCheck,
    Contribution::Segment,
];

/// The table of FM§6.1: each module id with its eight cells in the order of `KINDS`.
/// PH-16: the row `compact_tool` moved into the plugin `zygo-compact`; its verb `compact-tool` is a verb of `base`.
/// PH-23: the row `workspace_tool` moved into the plugin `zygo-workspace`; the cells of the row `workspace` are cells of
/// `base`.
const TABLE: [(&str, [&[&str]; 8]); 7] = [
    (
        "base",
        [
            &[],
            &["token", "session-start", "prompt", "pre-compact", "guard", "workspace"],
            &[
                "help",
                "status",
                "usage",
                "compact",
                "redaction",
                "guards",
                "work",
                "plugins",
                "marketplace",
                "profile",
                "compact-tool",
                "decision",
                "down",
                "ls",
                "workspace",
            ],
            &["redact", "attribution", "nav"],
            &["redaction", "attribution", "navigation"],
            &["agents", "act-lite", "secret-store", "providers", "server", "plugins", "repo-policy", "tmux", "workspace-files", "mail-twin"],
            &[
                "catalog",
                "server-token",
                "roles",
                "schema-rules",
                "provider-flags",
                "redaction",
                "update-clients",
                "output-style",
                "limits-members",
                "mail",
                "loadouts",
            ],
            &[],
        ],
    ),
    ("results", [&["result_view", "result_search", "result_tree"], &["trim"], &["results"], &["store"], &["output"], &[], &[], &["trimmed"]]),
    (
        "work_units",
        [
            &["work_begin", "work_verdict"],
            &["work"],
            &["units"],
            &["trailer"],
            &["scope", "trailers", "claims", "repeat", "dispositions"],
            &[],
            &[],
            &[],
        ],
    ),
    ("mail", [&["mail_send", "mail_read", "mail_list"], &[], &["mail"], &[], &[], &[], &[], &["name", "mail"]]),
    (
        "statusline",
        [
            &[],
            &["statusline"],
            &["statusline"],
            &[],
            &[],
            &["icons", "preview"],
            &["statusline"],
            &[
                "phase",
                "work",
                "worktree",
                "model",
                "profile",
                "ctx",
                "bar",
                "threshold",
                "tokens",
                "spend",
                "cache",
                "runtime",
                "stale",
                "marker",
                "update",
                "git",
                "effort",
                "mode",
                "percent",
            ],
        ],
    ),
    (
        "plan",
        [
            &["plan_status"],
            &[],
            &["plan"],
            &[],
            &[],
            &[],
            &[],
            &["plan.program", "plan.bar", "plan.count", "plan.running", "plan.blocked", "plan.round", "plan.ready", "plan.report", "plan.age"],
        ],
    ),
    ("lead_edit", [&[], &["role-guard"], &["lead-edit"], &[], &["lead"], &[], &["limits-lead-edit"], &[]]),
];

/// The modules with `Toggle::Always` (FM§6.1: `base` and the four new modules).
const ALWAYS: [&str; 4] = ["base", "statusline", "plan", "lead_edit"];

/// The five sites of FM§6.1 item 2: (file, function or the whole file outside `#[cfg(test)]`).
const SITES: [(&str, Option<&str>); 5] = [
    ("crates/zygo-hooks/src/trim.rs", None),
    ("crates/zygo-work/src/hooks.rs", Some("units_on")),
    ("crates/zygo-work/src/guards.rs", None),
    ("crates/zygo-hooks/src/session_start.rs", Some("with_overrides")),
    ("crates/zygo/src/cmd/help.rs", None),
];

/// The names that `m` declares of `kind`, in declaration order.
fn names(m: Module, kind: Contribution) -> Vec<&'static str> {
    let s = m.spec();
    match kind {
        Contribution::Tool => s.tools.iter().map(|d| d.name).collect(),
        Contribution::Hook => s.hooks.iter().map(|d| d.name).collect(),
        Contribution::Verb => s.verbs.iter().map(|d| d.name).collect(),
        Contribution::Segment => s.segments.iter().map(|d| d.name).collect(),
        Contribution::Sentence => s.sentences.iter().map(|d| d.name).collect(),
        Contribution::DoctorCheck => s.doctor_checks.iter().map(|d| d.name).collect(),
        Contribution::ConfigCheck => s.config_checks.iter().map(|d| d.name).collect(),
        Contribution::Guard => s.guards.iter().map(|d| d.name).collect(),
        Contribution::Metric => s.metrics.iter().map(|d| d.name).collect(),
    }
}

/// The cell of the table for `id` and `kind` without the `NOT_BUILT` names of that module and kind.
fn want(id: &str, kind: Contribution, cell: &[&'static str]) -> Vec<&'static str> {
    cell.iter().copied().filter(|n| !NOT_BUILT.iter().any(|(m, k, x, _)| *m == id && *k == kind && x == n)).collect()
}

/// The `[features]` key of each module of `Module::ALL` that has a toggle, then the key `work_units` of
/// `PLUGIN_TOGGLES`: the toggle of the former module (PH-24), still a field of the view and of the overrides.
fn toggle_keys() -> Vec<&'static str> {
    Module::ALL
        .iter()
        .filter_map(|m| match m.spec().toggle {
            Toggle::Key(k) => Some(k.key),
            Toggle::Always => None,
        })
        .chain(zygo_core::module::toggle_key("work_units").map(|k| k.key))
        .collect()
}

/// The workspace root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The source text of `rel` before its first `#[cfg(test)]` module (all of the file when it has none).
fn source(rel: &str) -> String {
    let text = std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("cannot read {rel}: {e}"));
    match text.find("#[cfg(test)]\nmod ") {
        Some(i) => text[..i].to_string(),
        None => text,
    }
}

/// The tokens of `src`, the text of `rel`.
fn tokens(rel: &str, src: &str) -> TokenStream {
    src.parse().unwrap_or_else(|e| panic!("cannot parse {rel}: {e:?}"))
}

/// The body of the first `fn name` in `ts`, also inside groups (an `impl` block).
fn fn_body(ts: &TokenStream, name: &str) -> Option<TokenStream> {
    let list: Vec<TokenTree> = ts.clone().into_iter().collect();
    for (i, t) in list.iter().enumerate() {
        let is_fn = matches!(t, TokenTree::Ident(f) if f == "fn");
        let named = matches!(list.get(i + 1), Some(TokenTree::Ident(n)) if n == name);
        if is_fn && named {
            return list[i + 2..].iter().find_map(|t| match t {
                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => Some(g.stream()),
                _ => None,
            });
        }
    }
    list.iter().find_map(|t| match t {
        TokenTree::Group(g) => fn_body(&g.stream(), name),
        _ => None,
    })
}

/// The reads `.k` of a key `k` of `keys` in `ts`, also inside groups (thus inside macro arguments): (line, `.k`). A
/// method call (`dir.results()`) and a field of a config table (`m.config.results.trim_threshold_bytes`) are not
/// reads.
fn toggle_reads(ts: &TokenStream, keys: &[&str]) -> Vec<(usize, String)> {
    let list: Vec<TokenTree> = ts.clone().into_iter().collect();
    let mut out = Vec::new();
    for (i, t) in list.iter().enumerate() {
        if let TokenTree::Group(g) = t {
            out.extend(toggle_reads(&g.stream(), keys));
            continue;
        }
        let dot = |j: usize| matches!(list.get(j), Some(TokenTree::Punct(p)) if p.as_char() == '.');
        let Some(TokenTree::Ident(k)) = list.get(i + 1) else { continue };
        if !dot(i) || !keys.iter().any(|key| k == key) {
            continue;
        }
        let method = is_paren(list.get(i + 2));
        let table_field = dot(i + 2) && matches!(list.get(i + 3), Some(TokenTree::Ident(_))) && !is_paren(list.get(i + 4));
        if !method && !table_field {
            out.push((k.span().start().line, format!(".{k}")));
        }
    }
    out
}

/// The lines of `a.b` in `ts`, also inside groups, where no `(` group follows `b`.
fn pair_count(ts: &TokenStream, a: &str, b: &str) -> Vec<usize> {
    let list: Vec<TokenTree> = ts.clone().into_iter().collect();
    let mut out = Vec::new();
    for (i, t) in list.iter().enumerate() {
        if let TokenTree::Group(g) = t {
            out.extend(pair_count(&g.stream(), a, b));
            continue;
        }
        let first = matches!(t, TokenTree::Ident(x) if x == a);
        let dot = matches!(list.get(i + 1), Some(TokenTree::Punct(p)) if p.as_char() == '.');
        let second = matches!(list.get(i + 2), Some(TokenTree::Ident(x)) if x == b);
        if first && dot && second && !is_paren(list.get(i + 3)) {
            out.push(list[i + 2].span().start().line);
        }
    }
    out.sort_unstable();
    out
}

/// `t` is a `(` group.
fn is_paren(t: Option<&TokenTree>) -> bool {
    matches!(t, Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
}

/// `ts` holds the tokens `seq` in a row (each an ident or one punctuation char), in one token list.
fn has_seq(ts: &TokenStream, seq: &[&str]) -> bool {
    let list: Vec<TokenTree> = ts.clone().into_iter().collect();
    let text = |t: &TokenTree| match t {
        TokenTree::Ident(x) => Some(x.to_string()),
        TokenTree::Punct(p) => Some(p.as_char().to_string()),
        _ => None,
    };
    let here = list.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(t, s)| text(t).as_deref() == Some(*s)));
    here || list.iter().any(|t| matches!(t, TokenTree::Group(g) if has_seq(&g.stream(), seq)))
}

/// The tokens of the planted text `src`.
fn planted(src: &str) -> TokenStream {
    tokens("planted text", src)
}

#[test] // FM§6.1 (the order, the table, the metrics note), FM§13 item 32, FM-G2
fn module_all_and_each_row_equal_the_table() {
    assert_eq!(Module::COUNT, 10);
    let ids: Vec<&str> = Module::ALL.iter().map(|m| m.as_str()).collect();
    let table_ids: Vec<&str> = TABLE.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, table_ids, "the order of Module::ALL");

    for (m, (id, cells)) in Module::ALL.into_iter().zip(TABLE) {
        for (kind, cell) in KINDS.into_iter().zip(cells) {
            assert_eq!(names(m, kind), want(id, kind, cell), "{kind:?} of {id}");
            for name in want(id, kind, cell) {
                assert_eq!(owner(kind, name).map(|o| o.as_str()), Some(id), "owner of {kind:?} {name}");
            }
        }
    }

    for (i, kind) in KINDS.into_iter().enumerate() {
        let all: Vec<&str> = TABLE.iter().flat_map(|(id, cells)| want(id, kind, cells[i])).collect();
        assert_eq!(declared(kind), all, "declared({kind:?})");
    }

    for m in Module::ALL {
        let id = m.as_str();
        match m.spec().toggle {
            Toggle::Always => assert!(ALWAYS.contains(&id), "{id} has Toggle::Always"),
            Toggle::Key(k) => {
                assert!(!ALWAYS.contains(&id), "{id} has a toggle key");
                assert_eq!(k.key, id, "the toggle key of {id}");
            }
        }
    }

    for (id, kind, name, cause) in NOT_BUILT {
        let i = KINDS.iter().position(|k| k == kind).unwrap_or_else(|| panic!("{kind:?} is not a kind of the table"));
        let cells = TABLE.iter().find(|(t, _)| t == id).map(|(_, c)| c).unwrap_or_else(|| panic!("{id} is not a module of the table"));
        assert!(cells[i].contains(name), "{name} is not in the {kind:?} cell of {id}");
        assert!(owner(*kind, name).is_none(), "{name} is built ({cause}): remove it from NOT_BUILT");
    }

    let metrics = |id: &str| Module::ALL.iter().find(|m| m.as_str() == id).map_or(0, |m| names(*m, Contribution::Metric).len());
    if declared(Contribution::Metric).is_empty() {
        for (id, _) in TABLE {
            assert_eq!(metrics(id), 0, "metrics of {id}");
        }
    } else {
        for (id, _) in TABLE {
            let n = match id {
                "results" | "work_units" => 2,
                _ => 0,
            };
            assert_eq!(metrics(id), n, "metrics of {id}");
        }
    }
}

#[test] // FM§6.1 items 2 and 3, FM§13 item 33, FM§11 PF3, HC-D11
fn no_module_toggle_is_read_by_a_field() {
    let keys = toggle_keys();
    assert!(keys.contains(&"results") && keys.contains(&"work_units"), "toggle keys: {keys:?}");
    assert_eq!(toggle_reads(&planted("let a = ov.results.unwrap_or(sv.results);"), &keys).len(), 2, "planted: two reads");
    assert_eq!(toggle_reads(&planted("let a = format!(\"{}\", v.work_units);"), &keys).len(), 1, "planted: a read in a macro");
    let none = "dir.results(); m.config.results.trim_threshold_bytes; m.config.mail.workspace.is_empty(); x.toggle(\"mail\");";
    assert_eq!(toggle_reads(&planted(none), &keys), Vec::<(usize, String)>::new(), "planted: no read");

    for (file, function) in SITES {
        let all = tokens(file, &source(file));
        let ts = match function {
            Some(f) => fn_body(&all, f).unwrap_or_else(|| panic!("no fn {f} in {file}")),
            None => all,
        };
        let reads: Vec<String> = toggle_reads(&ts, &keys)
            .into_iter()
            .filter(|(_, k)| !KEPT.iter().any(|(f, key, _)| *f == file && format!(".{key}") == *k))
            .map(|(line, k)| format!("{file}:{line}: {k}"))
            .collect();
        assert_eq!(reads, Vec::<String>::new(), "a module toggle is read by a field at a site of FM§6.1 item 2");
    }
    for (file, key, node) in KEPT {
        let reads = toggle_reads(&tokens(file, &source(file)), &keys);
        assert!(reads.iter().any(|(_, k)| *k == format!(".{key}")), "the read .{key} that {node} kept is not in {file}");
    }

    for file in ["crates/zygo-hooks/src/trim.rs", "crates/zygo-work/src/guards.rs", "crates/zygo/src/cmd/help.rs"] {
        assert!(source(file).contains("Toggles::new("), "{file} reads the toggles through Toggles");
    }
    let hooks = "crates/zygo-work/src/hooks.rs";
    let units_on = fn_body(&tokens(hooks, &source(hooks)), "units_on").expect("fn units_on");
    assert!(has_seq(&units_on, &["Toggles", ":", ":", "new"]), "units_on reads the toggles through Toggles");
    let guards = "crates/zygo-work/src/guards.rs";
    assert!(!has_seq(&tokens(guards, &source(guards)), &["fn", "store_on"]), "guards.rs has no fn store_on");
    let start = "crates/zygo-hooks/src/session_start.rs";
    let with_overrides = fn_body(&tokens(start, &source(start)), "with_overrides").expect("fn with_overrides");
    assert!(has_seq(&with_overrides, &["Module", ":", ":", "ALL"]), "with_overrides loops over Module::ALL");
    assert!(has_seq(&with_overrides, &["set_toggle"]), "with_overrides calls set_toggle");

    let ws = "crates/zygo-hooks/src/workspace.rs";
    let lines = pair_count(&tokens(ws, &source(ws)), "view", "mail");
    assert_eq!(lines.len(), 2, "the view.mail reads of {ws} (FM§13 item 33) are at the lines {lines:?}");

    let session = "crates/zygo-proxy/src/session.rs";
    let stage = "crates/zygo-proxy/src/redact_stage.rs";
    let forward = "crates/zygo-proxy/src/forward.rs";
    let features = fn_body(&tokens(session, &source(session)), "features").expect("fn features");
    assert!(has_seq(&features, &["redaction", ".", "content"]), "{session} fn features reads redaction.content");
    let stage_ts = tokens(stage, &source(stage));
    assert!(has_seq(&stage_ts, &["features", ".", "redaction", ".", "secrets"]), "{stage} reads features.redaction.secrets");
    assert!(has_seq(&stage_ts, &["features", ".", "redaction", ".", "content"]), "{stage} reads features.redaction.content");
    assert!(has_seq(&tokens(forward, &source(forward)), &["redaction", ".", "secrets"]), "{forward} reads redaction.secrets");
    for file in [session, stage, forward] {
        assert_eq!(toggle_reads(&tokens(file, &source(file)), &keys), Vec::<(usize, String)>::new(), "{file} reads a module toggle by a field");
    }
}
