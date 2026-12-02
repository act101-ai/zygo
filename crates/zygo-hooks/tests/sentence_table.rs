//! The sentence table `SENTENCES` of the mechanics text (feature modules design FM§6.8, FM-D10; host contract design
//! HC§6.3, HC§6.7 rule 3; acceptance items 19 and 20).

use zygo_core::module::{declared, order, Contribution};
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

#[test]
fn sentences_rows_match_the_declared_sentences() {
    assert_eq!(table_faults(&WORDS, &declared(Contribution::Sentence), &rows()), Vec::<String>::new());
}

#[test]
fn sentences_planted_declared_sentence_with_no_row_is_a_fault() {
    let mut decl = declared(Contribution::Sentence);
    decl.push("planted");
    assert_eq!(table_faults(&WORDS, &decl, &rows()), ["sentence planted: no row in the SENTENCES table"]);
}

#[test]
fn sentences_order_is_the_five_names() {
    assert_eq!(order::SENTENCES, ["redact", "attribution", "store", "nav", "trailer"]);
    assert_eq!(rows(), order::SENTENCES);
}

#[test]
fn sentences_text_is_the_act_lite_wording_and_only_nav_sets_text_for() {
    let texts: Vec<&str> = SENTENCES.iter().map(|s| s.text).collect();
    assert_eq!(texts, [redact!(), attribution!(), store!(), nav!(), trailer!()]);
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

/// The body of `mechanics` in the source has no `if` on a field of the view: the table and the gate choose.
#[test]
fn sentences_mechanics_source_has_no_if_on_the_view() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/session_text.rs")).unwrap();
    let start = src.find("pub fn mechanics(").expect("mechanics in the source");
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").expect("the end of mechanics")];
    let if_on_view = regex::Regex::new(r"\bif\b[^{]*\bv\.[a-z_]").unwrap();
    assert!(!if_on_view.is_match(body), "an `if` on a field of the view in mechanics:\n{body}");
}
