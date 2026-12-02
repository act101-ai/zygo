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

/// The body of `pub fn run()` in `src/cmd/mod.rs`: the dispatch of the command line, without its comment lines (the
/// lines that start with `//` after trim).
fn dispatch_source() -> String {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cmd/mod.rs")).unwrap();
    let start = src.find("\npub fn run() -> i32 {\n").expect("pub fn run() in src/cmd/mod.rs");
    let len = src[start + 1..].find("\n}\n").expect("the end of pub fn run()");
    src[start + 1..start + 1 + len].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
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

#[test] // FM§6.7: no other path to a verb in the dispatch (a name compare, a glob of `Cmd`)
fn verbtable_dispatch_names_no_verb_other_than_the_four_own_shell_paths() {
    let body = dispatch_source();
    let named: Vec<&str> = rows().into_iter().filter(|v| !OWN_SHELL_PATH.contains(v) && body.contains(&format!("\"{v}\""))).collect();
    assert_eq!(named, Vec::<&str>::new(), "verb names as string literals in the dispatch of src/cmd/mod.rs");
    for glob in ["use Cmd::", "Cmd::*"] {
        assert!(!body.contains(glob), "the dispatch of src/cmd/mod.rs contains `{glob}`");
    }
}

#[test] // FM§6.7: each command that is not a verb has an arm, so that it never reaches `run_verb` (`unknown verb`)
fn verbtable_each_command_that_is_not_a_verb_has_an_arm() {
    let verbs = rows();
    let commands = dispatch_commands();
    let cli = zygo::cmd::cli_command();
    let not_verbs: Vec<&str> = cli.get_subcommands().map(|c| c.get_name()).filter(|n| !verbs.contains(n)).collect();
    assert!(not_verbs.contains(&"claude"), "the subcommands were not found: {not_verbs:?}");
    let missing: Vec<&str> = not_verbs.into_iter().filter(|n| !commands.iter().any(|c| c == n)).collect();
    assert_eq!(missing, Vec::<&str>::new(), "commands that are not verbs with no arm in the dispatch of src/cmd/mod.rs");
}
