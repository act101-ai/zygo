//! The secret pass on one message before it leaves the machine (S§8.6, S-G4): the core pass
//! (`zygo_redact::secret_pass`), which the host serves as `secrets.check` with the redaction config of the user
//! scope and its deadline policy (D48).

use std::path::Path;

use serde_json::Value;

use crate::sync::sys::{self, Secret};

/// The result of the pass (`zygo_redact::secret_pass::Outcome`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// No pattern matched.
    Clear,
    /// The pattern ids that matched, sorted.
    Finding(Vec<String>),
    /// The pass could not run; the value is the check name.
    CouldNotRun(&'static str),
}

/// The check names of a pass that could not run (`zygo_redact::secret_pass`, the host's `message_json`); any other
/// text is `secret_pass`.
const CHECKS: [&str; 4] = ["act_lite_store", "redaction_patterns", "secret_timeout", "message_json"];

/// The pass on every key and string of `msg`, with the act-lite store of the checkout `main_root`.
pub fn check(msg: &Value, main_root: &Path) -> Outcome {
    match sys::get().secrets(&msg.to_string(), main_root) {
        Secret::Clear => Outcome::Clear,
        Secret::Finding(ids) => Outcome::Finding(ids),
        Secret::CouldNotRun(c) => Outcome::CouldNotRun(CHECKS.iter().copied().find(|k| *k == c).unwrap_or("secret_pass")),
    }
}
