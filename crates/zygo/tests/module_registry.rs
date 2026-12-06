//! The declared hooks and verbs of the module registry against the hook table and `VERB_SPECS` (host contract design
//! HC§6.2 rule 4, acceptance item 7).

use zygo::cmd::hook::TABLE;
use zygo_core::module::{declared, order, Contribution, Module, PLUGIN_DECLS};
use zygo_core::registry::{table_faults, Words};
use zygo_core::verbs::VERB_SPECS;

/// The words of the hook table. The fault texts are the templates of HC§6.7 rule 3 with these words, which node FM-8
/// chose (no spec fixes them): `hook <name>: no row in the hook table`, `hook row <row>: no hook of the declared hooks
/// has this id`.
const HOOK_WORDS: Words = Words { entry: "hook", table: "hook", set: "the declared hooks" };

/// The row names of `TABLE`, in table order.
fn hook_rows() -> Vec<&'static str> {
    TABLE.iter().map(|h| h.name).collect()
}

#[test] // HC§11 item 7 (hooks), FM§6.6
fn module_hooks_equal_the_hook_table() {
    assert_eq!(table_faults(&HOOK_WORDS, &declared(Contribution::Hook), &hook_rows()), Vec::<String>::new());
    for module in Module::ALL {
        for h in module.spec().hooks {
            let row = TABLE.iter().find(|r| r.name == h.name).unwrap();
            assert_eq!(h.reads_stdin, row.reads_stdin, "reads_stdin of hook {}", h.name);
        }
    }
}

#[test] // HC§6.7 rule 3, text 1: a declared hook with no row in `TABLE` (FM§6.16)
fn module_hooks_a_declared_hook_with_no_row_is_a_fault() {
    let mut names = declared(Contribution::Hook);
    names.push("planted-hook");
    assert_eq!(table_faults(&HOOK_WORDS, &names, &hook_rows()), ["hook planted-hook: no row in the hook table"]);
}

#[test] // HC§6.7 rule 3, text 3: a row of `TABLE` that names no declared hook
fn module_hooks_a_row_that_names_no_declared_hook_is_a_fault() {
    let mut rows = hook_rows();
    rows.push("planted-row");
    assert_eq!(table_faults(&HOOK_WORDS, &declared(Contribution::Hook), &rows), ["hook row planted-row: no hook of the declared hooks has this id"]);
}

#[test]
fn module_hook_deadlines_equal_the_code_bounds() {
    // The hooks of each module and of each descriptor that moved out of a module (`PLUGIN_DECLS`, PH§6.13, PH-24:
    // `role-guard` is a hook of the former module `lead_edit`).
    let specs = || Module::ALL.iter().map(|m| m.spec()).chain(PLUGIN_DECLS.iter().map(|(_, s)| *s));
    let deadline = |name: &str| specs().flat_map(|s| s.hooks.iter()).find(|h| h.name == name).unwrap_or_else(|| panic!("hook {name}")).deadline;
    assert_eq!(deadline("statusline"), Some(zygo_hooks::statusline::BOUND));
    assert_eq!(deadline("role-guard"), Some(zygo_work::lead_edit::BOUND));
}

#[test]
fn module_verbs_equal_verb_specs() {
    let rows: Vec<&str> = VERB_SPECS.iter().map(|v| v.name).collect();
    let words = Words { entry: "verb", table: "VERB_SPECS", set: "the module registry" };
    assert_eq!(table_faults(&words, &declared(Contribution::Verb), &rows), Vec::<String>::new());
}

#[test]
fn module_order_verbs_is_the_verb_specs_order() {
    let rows: Vec<&str> = VERB_SPECS.iter().map(|v| v.name).collect();
    assert_eq!(order::VERBS, rows);
}
