//! The arguments of `work_begin` (§13.3): the code of `crates/zygo-work/src/hooks.rs` (`BeginArgs`, `valid_unit`),
//! moved with the tool and the hook `work` (PH-24).

use std::path::Path;

use serde_json::Value;

/// Chosen bound per `files` path: POSIX `PATH_MAX`, so `begin.json` stays bounded (64 × 4,096 + 1,024 bytes ≈ 265 KiB).
pub const MAX_PATH_BYTES: usize = 4096;
pub const PATH_OVER_4096: &str = "`files` has a path over 4,096 bytes";

fn valid_segment(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// §13.1: `<source>:<id>[:<part>]`, each segment 1–48 of `[A-Za-z0-9._-]` starting alphanumeric, ≤ 128 bytes.
pub fn valid_unit(s: &str) -> bool {
    let n = s.split(':').count();
    s.len() <= 128 && (2..=3).contains(&n) && s.split(':').all(valid_segment)
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeginArgs {
    pub unit: String,
    pub round: u32,
    pub check: String,
    pub files: Vec<String>,
}

impl BeginArgs {
    /// `work_begin` arguments (§13.3); `check` and `files` optional, unknown keys ignored.
    pub fn parse(v: &Value) -> Result<BeginArgs, String> {
        let unit = v.get("unit").and_then(Value::as_str).ok_or("`unit` must be a string")?;
        if !valid_unit(unit) {
            return Err(format!(
                "`unit` must be <source>:<id>[:<part>], each 1-48 of [A-Za-z0-9._-] starting alphanumeric, at most 128 bytes: `{unit}`"
            ));
        }
        let round = v
            .get("round")
            .and_then(Value::as_u64)
            .filter(|r| *r >= 1)
            .and_then(|r| u32::try_from(r).ok())
            .ok_or("`round` must be an integer from 1")?;
        let check = match v.get("check") {
            None | Some(Value::Null) => String::new(),
            Some(c) => c.as_str().ok_or("`check` must be a string")?.to_string(),
        };
        let files: Vec<String> = match v.get("files") {
            None | Some(Value::Null) => Vec::new(),
            Some(f) => f
                .as_array()
                .ok_or("`files` must be an array of strings")?
                .iter()
                .map(|x| x.as_str().map(String::from).ok_or("`files` must be an array of strings"))
                .collect::<Result<_, _>>()?,
        };
        let a = BeginArgs { unit: unit.to_string(), round, check, files };
        // The limits first: the shape error below repeats the path.
        a.validate()?;
        for f in &a.files {
            let absolute = f.starts_with(['/', '\\']) || f.as_bytes().get(1) == Some(&b':') || Path::new(f).is_absolute();
            if f.is_empty() || absolute || f.split(['/', '\\']).any(|s| s == "..") {
                return Err(format!("`files` must hold repository-relative paths without `..`: `{f}`"));
            }
        }
        Ok(a)
    }

    /// §13.3: `check` ≤ 1,024 bytes, `files` ≤ 64 paths; each path ≤ `MAX_PATH_BYTES` (chosen).
    pub fn validate(&self) -> Result<(), String> {
        if self.check.len() > 1024 {
            return Err("`check` is over 1,024 bytes".into());
        }
        if self.files.len() > 64 {
            return Err("`files` has more than 64 paths".into());
        }
        if self.files.iter().any(|f| f.len() > MAX_PATH_BYTES) {
            return Err(PATH_OVER_4096.into());
        }
        Ok(())
    }
}
