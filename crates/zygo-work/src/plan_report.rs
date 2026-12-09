//! The plan report store (status-line-design SL§6.7, SL-D13, SL-C3): the file
//! `plan-status.json` in the session folder, its write rules, its read rules, its end
//! and its age.
//!
//! The report is in the session folder only (SL§3). It has an end (`END_SECS`). The
//! secret check is the caller's: a text with a secret, or a text that the check could
//! not examine, is not stored (SL§6.7 "Secret pass"). The module writes nothing to the
//! terminal.

use serde::Serialize;
use zygo_core::session_dir::{write_atomic, SessionDir};

use crate::plan::{check_program, read_capped};

/// The name of the report file in the session folder (SL-D13).
pub const FILE: &str = "plan-status.json";

/// A report older than this number of seconds (4 hours) is not shown (SL§6.7 "End of a report").
pub const END_SECS: u64 = 14_400;

/// The largest trimmed text, in bytes (SL§6.7).
pub const TEXT_MAX: usize = 200;

/// The refusal line for `Secret::Finding` (SL§6.7 "Secret pass").
pub const SECRET_FOUND: &str = "plan_status: the text holds a secret; not stored";

/// The refusal line for `Secret::CouldNotRun` (SL§6.7 "Secret pass").
pub const SECRET_NOT_RUN: &str = "plan_status: the secret check did not run; not stored";

/// A report older than this number of seconds (30 minutes) is old (SL§6.7 "Age").
const OLD_SECS: u64 = 1_800;

/// The largest report file that is read, in bytes (SL§6.7 "Read").
const FILE_MAX: u64 = 4096;

/// One stored report (SL-D13). Serialized, it is a fact of the plugin `zygo-work` (PH-24).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Report {
    /// The time of the store, in seconds since the Unix epoch.
    pub at: u64,
    /// The trimmed text.
    pub text: String,
    /// The program, when given and valid.
    pub program: Option<String>,
    /// The round 1 to 99, when given and valid.
    pub round: Option<u8>,
}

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

/// The reason for a program that `check_program` refuses.
const BAD_PROGRAM: &str = "expected a program name (1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not .) or a path docs/<dir>/<program>[/graph.md]";

/// The reason for a round outside 1 to 99.
const BAD_ROUND: &str = "the round is not 1 to 99";

/// The rules of SL§6.7 on a trimmed text: 1 to `TEXT_MAX` bytes and one line with no
/// control character (`char::is_control`: C0, DEL, C1). Store and load use this one
/// function. `Err` is the reason, without the prefix.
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

/// Stores a report (SL§6.7). The text is trimmed. Then the rules apply in the order
/// text, program, round, and last `secret` on the trimmed text, then on the program when there is one (D3); the first refusal is
/// returned, and a later check is not called. Then one `write_atomic` of the object of
/// SL-D13. Each `Err` is the whole line `plan_status: <reason>`; after an `Err` no file
/// is written or changed.
pub fn store(
    dir: &SessionDir,
    text: &str,
    program: Option<&str>,
    round: Option<i64>,
    now: u64,
    secret: &dyn Fn(&str) -> Secret,
) -> Result<(), String> {
    let text = check_text(text.trim()).map_err(|r| format!("plan_status: {r}"))?;
    if let Some(p) = program
        && check_program(p).is_err()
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
    write_atomic(&dir.root.join(FILE), &bytes).map_err(|e| format!("plan_status: the report was not written: {e}"))
}

/// Reads the report (SL§6.7 "Read"), or `None`. The file is a regular file of at most
/// 4 KiB (`read_capped`: no symbolic link is followed, a FIFO does not make the call
/// wait). It is a JSON object with `v` exactly 1, `at` a `u64` and `text` a string;
/// other keys are ignored. The rules of the store apply again to each field: a bad
/// `text` is `None`, a bad `program` or `round` is absent. A report older than
/// `END_SECS` is `None`, and the file stays. An `at` in the future is kept.
pub fn load(dir: &SessionDir, now: u64) -> Option<Report> {
    let bytes = read_capped(&dir.root.join(FILE), FILE_MAX)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let obj = value.as_object()?;
    if obj.get("v")?.as_u64()? != 1 {
        return None;
    }
    let at = obj.get("at")?.as_u64()?;
    let text = check_text(obj.get("text")?.as_str()?.trim()).ok()?;
    if now.saturating_sub(at) > END_SECS {
        return None;
    }
    let program = obj.get("program").and_then(|p| p.as_str()).filter(|p| check_program(p).is_ok()).map(str::to_string);
    let round = obj.get("round").and_then(|r| r.as_i64()).and_then(check_round);
    Some(Report { at, text: text.to_string(), program, round })
}

/// Removes the report file; a missing file is `Ok`.
pub fn clear(dir: &SessionDir) -> anyhow::Result<()> {
    match std::fs::remove_file(dir.root.join(FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The age text of a report (SL§6.7 "Age"): `<1m`, `<n>m` below 60 minutes, else
/// `<n>h`; each rounds down. An `at` in the future gives `<1m`.
pub fn age(at: u64, now: u64) -> String {
    let secs = now.saturating_sub(at);
    if secs < 60 {
        "<1m".to_string()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// True when the report is older than 30 minutes (SL§6.7 "Age").
pub fn old(at: u64, now: u64) -> bool {
    now.saturating_sub(at) > OLD_SECS
}
