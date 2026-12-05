//! The sentence table `SENTENCES` of the mechanics text (feature modules design FM§6.8, FM-D10; host contract design
//! HC§6.3, HC§6.7 rule 3; acceptance items 19 and 20).

use zygo_core::module::{declared, gate_of, order, Contribution, Module, Need, Toggle, ViewUse};
use zygo_core::registry::{table_faults, Words};
use zygo_core::session_view::SessionView;
use zygo_hooks::session_text::{mechanics, SENTENCES};

const WORDS: Words = Words { entry: "sentence", table: "SENTENCES", set: "the module registry" };

// The words of each sentence before FM-14, as literals. The marker of the first sentence is split in two literals.
macro_rules! redact {
    () => {
        concat!("`[REDACTED", ":<id>]` marks a secret zygo removed; never write it into a file.")
    };
}
macro_rules! attribution {
    () => {
        "Never add Claude attribution to commits, pull request titles or bodies, tags, release notes or comments: no `Co-Authored-By: Claude` trailer, no `noreply@anthropic.com` address, no `Generated with Claude Code` line and no Claude session link."
    };
}
macro_rules! store {
    () => {
        "Large tool outputs are stored by zygo; read them with result_view, result_search or result_tree using the id in the marker; do not shorten output with head or tail."
    };
}
macro_rules! nav {
    () => {
        "Use act-lite's skeleton, symbols or repo_outline before reading a whole source file."
    };
}
macro_rules! trailer {
    () => {
        "Add the commit trailers `Zygo-Session: <session>` and, when your brief names a unit, `Zygo-Work: <unit>`, each on its own line at the end of the message."
    };
}

/// The names of the rows of `SENTENCES`, in row order.
fn rows() -> Vec<&'static str> {
    SENTENCES.iter().map(|s| s.name).collect()
}

/// The declared sentences of the modules: the sentences of the table. `trailer` is a declaration of `PLUGIN_DECLS`,
/// a sentence of the plugin `zygo-work` (PH-24), with no row.
fn module_sentences() -> Vec<&'static str> {
    declared(Contribution::Sentence).into_iter().filter(|n| zygo_core::module::owner(Contribution::Sentence, n).is_some()).collect()
}

#[test]
fn sentences_rows_match_the_declared_sentences() {
    assert_eq!(table_faults(&WORDS, &module_sentences(), &rows()), Vec::<String>::new());
}

#[test]
fn sentences_planted_declared_sentence_with_no_row_is_a_fault() {
    let mut decl = module_sentences();
    decl.push("planted");
    assert_eq!(table_faults(&WORDS, &decl, &rows()), ["sentence planted: no row in the SENTENCES table"]);
}

#[test]
fn sentences_order_is_the_five_names() {
    assert_eq!(order::SENTENCES, ["redact", "attribution", "store", "nav", "trailer"]);
    assert_eq!(rows(), order::SENTENCES[..4], "PH-24: `trailer` is of the plugin zygo-work");
}

#[test]
fn sentences_text_is_the_act_lite_wording_and_only_nav_sets_text_for() {
    let texts: Vec<&str> = SENTENCES.iter().map(|s| s.text).collect();
    assert_eq!(texts, [redact!(), attribution!(), store!(), nav!()]);
    // PH-24: the plugin `zygo-work` holds the words of `trailer`.
    let plugin = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins/zygo-work/src/sentence.rs")).unwrap();
    assert!(plugin.contains(trailer!()), "the words of trailer are not in the plugin");
    let with: Vec<&str> = SENTENCES.iter().filter(|s| s.text_for.is_some()).map(|s| s.name).collect();
    assert_eq!(with, ["nav"]);
}

/// For each of the eight values of (`results`, `navigation`, `work_units`), the text of the code before FM-14.
#[test]
fn sentences_mechanics_gives_the_text_of_before_for_each_of_the_eight_views() {
    let expected: [(bool, bool, bool, &str); 8] = [
        (false, false, false, concat!(redact!(), " ", attribution!())),
        (true, false, false, concat!(redact!(), " ", attribution!(), " ", store!())),
        (false, true, false, concat!(redact!(), " ", attribution!(), " ", nav!())),
        (true, true, false, concat!(redact!(), " ", attribution!(), " ", store!(), " ", nav!())),
        (false, false, true, concat!(redact!(), " ", attribution!(), " ", trailer!())),
        (true, false, true, concat!(redact!(), " ", attribution!(), " ", store!(), " ", trailer!())),
        (false, true, true, concat!(redact!(), " ", attribution!(), " ", nav!(), " ", trailer!())),
        (true, true, true, concat!(redact!(), " ", attribution!(), " ", store!(), " ", nav!(), " ", trailer!())),
    ];
    for (results, navigation, work_units, text) in expected {
        let v = SessionView { results, navigation, work_units, ..SessionView::default() };
        assert_eq!(mechanics(&v), text, "results {results}, navigation {navigation}, work_units {work_units}");
    }
}

/// The act101 navigation plugin gives the act101 wording of `nav` (NP§6.3), through `text_for`.
#[test]
fn sentences_mechanics_names_act101_for_an_act101_view() {
    let v = SessionView { results: true, navigation: true, work_units: true, navigation_plugin: Some("act101".into()), ..SessionView::default() };
    assert_eq!(
        mechanics(&v),
        concat!(
            redact!(),
            " ",
            attribution!(),
            " ",
            store!(),
            " Use act101's skeleton, symbols or repo_outline before reading a whole source file. ",
            trailer!()
        )
    );
}

/// The body of `mechanics` in the source reads no field of the view but the client (`v.agent`, for `HostCtx`): no
/// `if` and no other read on a field. The view goes only to the view source of `Toggles` and to `text_for` and
/// `also`. Comment lines are skipped.
#[test]
fn sentences_mechanics_source_reads_no_field_of_the_view() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/session_text.rs")).unwrap();
    let start = src.find("pub fn mechanics(").expect("mechanics in the source");
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").expect("the end of mechanics")];
    let field = regex::Regex::new(r"\bv\.[A-Za-z_]+").unwrap();
    let reads: Vec<&str> = body
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .flat_map(|l| field.find_iter(l).map(|m| m.as_str()))
        .filter(|r| *r != "v.agent")
        .collect();
    assert_eq!(reads, Vec::<&str>::new(), "a field of the view is read in mechanics:\n{body}");
}

/// `mechanics` makes its gate with the view as the one source and the session folder fact `true` (FM§6.8). That is
/// correct only when no sentence gate (of the module or of the declaration, and of each `also` module) needs a session
/// folder, and each toggle that the gate reads is `Always` or a view value (`ViewUse::Replaces`).
#[test]
fn sentences_gates_read_only_the_view() {
    fn toggle_from_the_view(m: Module) -> bool {
        match m.spec().toggle {
            Toggle::Always => true,
            Toggle::Key(k) => k.view == ViewUse::Replaces,
        }
    }
    for s in SENTENCES {
        let (m, g) = gate_of(Contribution::Sentence, s.name).expect("a declared sentence");
        let gates = [&m.spec().gate, g];
        for gate in gates {
            assert!(!gate.needs.iter().any(|n| matches!(n, Need::SessionDir)), "sentence {}: a gate needs a session folder", s.name);
        }
        assert!(toggle_from_the_view(m), "sentence {}: module {} has a toggle that is not a view value", s.name, m.spec().id);
        for id in gates.iter().flat_map(|g| g.also.iter()) {
            let a = id.parse::<Module>().expect("an also entry is a module id");
            assert!(toggle_from_the_view(a), "sentence {}: also module {id} has a toggle that is not a view value", s.name);
        }
    }
}
