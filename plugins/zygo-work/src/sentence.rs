//! The session-text sentence `trailer` (§8.6 item 7, §13.4): the row `trailer` of `SENTENCES` of
//! `crates/zygo-hooks/src/session_text.rs`, moved with the module `work_units` (PH-24). The core places it at its name
//! in `order::SENTENCES`; the toggle `work_units` of the plugin gates it, as the module toggle did.

/// The name of the sentence.
pub const TRAILER: &str = "trailer";

/// The words of the sentence.
pub const TRAILER_TEXT: &str = "Add the commit trailers `Zygo-Session: <session>` and, when your brief names a unit, `Zygo-Work: <unit>`, each on its own line at the end of the message.";

/// The text of the sentence `name`; none for a name of no sentence.
pub fn sentence(name: &str) -> Option<String> {
    (name == TRAILER).then(|| TRAILER_TEXT.to_string())
}
