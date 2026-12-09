//! The write of the plan report (status line design SL§6.7, SL-D13): the file `plan-status.json` of the session
//! folder, as `store` of `crates/zygo-work/src/plan_report.rs` writes it, moved with the tool `plan_status` (PH-24).
//! The read rules stay with the status line frame, which reads the file.

use serde::Serialize;

use crate::Host;

/// The name of the report file in the session folder (SL-D13).
pub const FILE: &str = "plan-status.json";

/// The largest trimmed text, in bytes (SL§6.7).
pub const TEXT_MAX: usize = 200;

/// The refusal line for `Secret::Finding` (SL§6.7 "Secret pass").
pub const SECRET_FOUND: &str = "plan_status: the text holds a secret; not stored";

/// The refusal line for `Secret::CouldNotRun` (SL§6.7 "Secret pass").
pub const SECRET_NOT_RUN: &str = "plan_status: the secret check did not run; not stored";

/// The refusal line for a program that the secret check finds a secret in (SL§6.7 "Secret pass", D3).
pub const SECRET_IN_PROGRAM: &str = "plan_status: the program holds a secret; not stored";

/// The result of the secret check on the text (SL§6.7 "Secret pass").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Secret {
    /// No secret was found.
    Clear,
    /// The check found a secret.
    Finding,
    /// The check did not run.
    CouldNotRun,
}

/// The reason for a program that `program_name` refuses.
const BAD_PROGRAM: &str = "expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]";

/// The reason for a round outside 1 to 99.
const BAD_ROUND: &str = "the round is not 1 to 99";

/// True when `s` is a program name (SL§6.7): 1 to 48 of `[A-Za-z0-9._-]`, the first not `.`.
pub fn program_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 48 && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// True when `s` is a `program` value: a [`program_name`], or the path form `docs/<dir>/<program>[/graph.md]`, each part a
/// program name, `.` parts dropped (no `..`, no root). The copy of `zygo_core::statusline::check_program`.
pub fn program_value(s: &str) -> bool {
    use std::path::Component;
    if program_name(s) {
        return true;
    }
    let mut parts: Vec<&str> = Vec::new();
    for c in std::path::Path::new(s).components() {
        match c {
            Component::Normal(n) => match n.to_str().filter(|n| program_name(n)) {
                Some(n) => parts.push(n),
                None => return false,
            },
            Component::CurDir => {}
            _ => return false,
        }
    }
    match parts[..] {
        [name] => name != "graph.md",
        ["docs", _, _] | ["docs", _, _, "graph.md"] => true,
        _ => false,
    }
}

/// The rules of SL§6.7 on a trimmed text: 1 to `TEXT_MAX` bytes and one line with no control character
/// (`char::is_control`: C0, DEL, C1). `Err` is the reason, without the prefix.
fn check_text(text: &str) -> Result<&str, &'static str> {
    if text.is_empty() {
        return Err("the text is empty");
    }
    if text.len() > TEXT_MAX {
        return Err("the text is over 200 bytes");
    }
    if text.chars().any(char::is_control) {
        return Err("the text holds a control character");
    }
    Ok(text)
}

/// The round when it is 1 to 99 (SL§6.7).
fn check_round(round: i64) -> Option<u8> {
    if (1..=99).contains(&round) {
        Some(round as u8)
    } else {
        None
    }
}

/// The file object of SL-D13, in key order `v, at, text, program, round`.
#[derive(Serialize)]
struct Wire<'a> {
    v: u8,
    at: u64,
    text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    round: Option<u8>,
}

/// Stores a report (SL§6.7). The text is trimmed. Then the rules apply in the order text, program, round, and last
/// `secret` on the trimmed text, then on the program when there is one (D3); the first refusal is returned, and a
/// later check is not called. Then one atomic write
/// of the object of SL-D13 to the session folder. Each `Err` is the whole line `plan_status: <reason>`; after an `Err`
/// no file is written or changed.
pub fn store(
    host: &dyn Host,
    text: &str,
    program: Option<&str>,
    round: Option<i64>,
    now: u64,
    secret: &dyn Fn(&str) -> Secret,
) -> Result<(), String> {
    let text = check_text(text.trim()).map_err(|r| format!("plan_status: {r}"))?;
    if let Some(p) = program
        && !program_value(p)
    {
        return Err(format!("plan_status: {BAD_PROGRAM}"));
    }
    let round = match round {
        None => None,
        Some(r) => Some(check_round(r).ok_or_else(|| format!("plan_status: {BAD_ROUND}"))?),
    };
    match secret(text) {
        Secret::Clear => {}
        Secret::Finding => return Err(SECRET_FOUND.to_string()),
        Secret::CouldNotRun => return Err(SECRET_NOT_RUN.to_string()),
    }
    if let Some(p) = program {
        match secret(p) {
            Secret::Clear => {}
            Secret::Finding => return Err(SECRET_IN_PROGRAM.to_string()),
            Secret::CouldNotRun => return Err(SECRET_NOT_RUN.to_string()),
        }
    }
    let wire = Wire { v: 1, at: now, text, program, round };
    let bytes = serde_json::to_vec(&wire).map_err(|e| format!("plan_status: the report was not written: {e}"))?;
    host.write_session(FILE, &bytes).map_err(|e| format!("plan_status: the report was not written: {e}"))
}
