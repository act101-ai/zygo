//! The declared hooks and verbs of the module registry against the hook table and `VERB_SPECS` (host contract design
//! HC§6.2 rule 4, acceptance item 7).

use zygo::cmd::hook::TABLE;
use zygo_core::module::{declared, order, Contribution, Module};
use zygo_core::registry::{table_faults, Words};
use zygo_core::verbs::VERB_SPECS;

#[test]
fn module_hooks_equal_the_hook_table() {
    let rows: Vec<&str> = TABLE.iter().map(|h| h.name).collect();
    let words = Words { entry: "hook", table: "hook", set: "the module registry" };
    assert_eq!(table_faults(&words, &declared(Contribution::Hook), &rows), Vec::<String>::new());
    for module in Module::ALL {
        for h in module.spec().hooks {
            let row = TABLE.iter().find(|r| r.name == h.name).unwrap();
            assert_eq!(h.reads_stdin, row.reads_stdin, "reads_stdin of hook {}", h.name);
        }
    }
}

#[test]
fn module_hook_deadlines_equal_the_code_bounds() {
    let deadline = |name: &str| Module::ALL.iter().flat_map(|m| m.spec().hooks.iter()).find(|h| h.name == name).unwrap().deadline;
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
