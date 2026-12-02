//! The verb table against the declared verbs, and the command line dispatch by verb name (feature modules design
//! FM§6.7 "The command line", FM-D9; host contract design HC§6.7 rule 3; acceptance item 18).

use zygo_core::module::{declared, order, Contribution};
use zygo_core::registry::{table_faults, Words};
use zygo_core::verbs::VERB_SPECS;

/// The words of the verb table (the words of `module_verbs_equal_verb_specs` in `module_registry.rs`).
const WORDS: Words = Words { entry: "verb", table: "VERB_SPECS", set: "the module registry" };

/// The verbs that keep an arm of their own in the dispatch: each has a shell path of its own (FM§6.7).
const OWN_SHELL_PATH: [&str; 4] = ["down", "ls", "decision", "mail"];

/// The names of `VERB_SPECS`, in table order.
fn rows() -> Vec<&'static str> {
    VERB_SPECS.iter().map(|v| v.name).collect()
}

#[test] // FM§13 item 18, HC§6.7 rule 3
fn verbtable_declared_verbs_equal_verb_specs() {
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Verb), &rows()), Vec::<String>::new());
}

#[test] // FM§13 item 18: a planted declared verb with no row is a fault
fn verbtable_a_planted_declared_verb_with_no_row_is_a_fault() {
    let mut names = declared(Contribution::Verb);
    names.push("planted-verb");
    assert_eq!(table_faults(&WORDS, &names, &rows()), ["verb planted-verb: no row in the VERB_SPECS table"]);
}

#[test] // FM§6.7 "The declaration", HC§11 item 7
fn verbtable_order_verbs_is_the_verb_specs_order() {
    assert_eq!(order::VERBS, rows());
}

/// The kebab-case name of a `Cmd` variant: the name clap gives its subcommand (`CompactTool` → `compact-tool`).
fn kebab(variant: &str) -> String {
    let mut out = String::new();
    for (i, c) in variant.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The body of `pub fn run()` in `src/cmd/mod.rs`: the dispatch of the command line.
fn dispatch_source() -> String {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cmd/mod.rs")).unwrap();
    let start = src.find("\npub fn run() -> i32 {\n").expect("pub fn run() in src/cmd/mod.rs");
    let len = src[start + 1..].find("\n}\n").expect("the end of pub fn run()");
    src[start + 1..start + 1 + len].to_string()
}

/// Each `Cmd` variant that the dispatch names, as its subcommand name, in source order, once.
fn dispatch_commands() -> Vec<String> {
    let body = dispatch_source();
    let mut names: Vec<String> = Vec::new();
    for (at, _) in body.match_indices("Cmd::") {
        let ident: String = body[at + 5..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let name = kebab(&ident);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[test] // FM§6.7 "The command line": an arm only for a command that is not a verb and for the four own shell paths
fn verbtable_dispatch_has_an_arm_only_for_a_non_verb_and_the_four_own_shell_paths() {
    let commands = dispatch_commands();
    assert!(commands.contains(&"claude".to_string()), "the dispatch was not found: {commands:?}");
    let verbs = rows();
    let extra: Vec<&String> = commands.iter().filter(|c| verbs.contains(&c.as_str()) && !OWN_SHELL_PATH.contains(&c.as_str())).collect();
    assert_eq!(extra, Vec::<&String>::new(), "verbs with an arm of their own in the dispatch of src/cmd/mod.rs");
    for verb in OWN_SHELL_PATH {
        assert!(commands.iter().any(|c| c == verb), "the verb {verb} has no arm of its own: {commands:?}");
    }
}
