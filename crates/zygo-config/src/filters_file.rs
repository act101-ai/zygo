//! Declarative shaping filter configuration (`filters.toml`, `[plugin.zygo-shaping]`).
//!
//! Validation rules mirror `FilterSet::parse_toml` of `zygo-shaping` so invalid filter schemas or regular
//! expressions fail `zygo config check` and `zygo workspace approve` without echoing raw user input.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use regex::RegexBuilder;
use serde::Deserialize;
use toml::Value;
use zygo_core::esc;

use crate::check::regex_error;
use crate::repo_file::syntax_error;

/// Built-in `[plugin.<name>]` key holding the snapshotted declarative filters at launch.
pub const SHAPING_PLUGIN: &str = "zygo-shaping";

/// User declarative filters file name, stored beside `config.toml`.
pub const FILTERS_FILE: &str = "filters.toml";

/// Built-in placed filter names that declarative rules must never shadow.
const PLACED_NAMES: [&str; 5] = ["cargo-test", "pytest", "go-test", "js-test", "dedup"];

/// Compiled NFA memory limit enforced per pattern (`1 MiB`), matching `zygo-shaping`.
const MAX_REGEX_SIZE: usize = 1 << 20;

/// Sibling `filters.toml` path for the user config file `config_file`.
pub fn user_filters_path(config_file: &Path) -> PathBuf {
    match config_file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(FILTERS_FILE),
        _ => config_file.with_file_name(FILTERS_FILE),
    }
}

/// Validates declarative filters TOML document `text` labeled `path`.
///
/// Empty or whitespace-only text returns an empty `toml::Table`. On syntax, schema, identifier, shadowing, or regex
/// errors, returns one line beginning with `<escaped_path>: ...`.
pub fn validate_filters_toml(path: &str, text: &str) -> Result<toml::Table, String> {
    let label = esc(path);
    if text.trim().is_empty() {
        return Ok(toml::Table::new());
    }
    let root: toml::Table = toml::from_str(text).map_err(|e| format!("{label}: {}", syntax_error(text, e.message(), e.span())))?;
    validate_filters_table(path, &root)?;
    Ok(root)
}

/// Validates a parsed TOML table matching the declarative filters / `[plugin.zygo-shaping]` schema.
pub fn validate_filters_table(path: &str, root: &toml::Table) -> Result<(), String> {
    let label = esc(path);
    for key in root.keys() {
        if key != "schema_version" && key != "filters" {
            return Err(format!("{label}: unknown key {}", esc(key)));
        }
    }
    if let Some(v) = root.get("schema_version") {
        match v.as_integer() {
            Some(1) => {}
            Some(other) => return Err(format!("{label}: unsupported schema_version {other} (expected 1)")),
            None => return Err(format!("{label}: schema_version must be integer 1")),
        }
    }
    let Some(filters_val) = root.get("filters") else {
        return Ok(());
    };
    let Some(filters_table) = filters_val.as_table() else {
        return Err(format!("{label}: filters must be a TOML table"));
    };
    for (name, val) in filters_table {
        validate_filter_entry(&label, name, val)?;
    }
    Ok(())
}

/// Merges `user_filters > repo_filters > base` into a `[plugin.zygo-shaping]` TOML table.
///
/// Entries under `[filters.<name>]` replace lower-layer entries wholesale per filter name. Returns an empty table
/// when no input supplies `schema_version` or any filter entry.
pub fn merged_shaping_plugin_table(
    user_filters: Option<&toml::Table>,
    repo_filters: Option<&toml::Table>,
    base: Option<&toml::Table>,
) -> toml::Table {
    let mut out = toml::Table::new();
    let mut filters_out = toml::Table::new();
    let mut has_schema_version = false;

    if let Some(base_tbl) = base {
        for (k, v) in base_tbl {
            if k != "filters" && k != "schema_version" {
                out.insert(k.clone(), v.clone());
            }
        }
    }

    for layer in [base, repo_filters, user_filters].into_iter().flatten() {
        if layer.contains_key("schema_version") {
            has_schema_version = true;
        }
        if let Some(f) = layer.get("filters").and_then(Value::as_table) {
            for (name, entry) in f {
                filters_out.insert(name.clone(), entry.clone());
            }
        }
    }

    if !filters_out.is_empty() || has_schema_version {
        out.insert("schema_version".into(), Value::Integer(1));
    }
    if !filters_out.is_empty() {
        out.insert("filters".into(), Value::Table(filters_out));
    }
    out
}

/// Sorted filter names present in a validated filters table (for review summaries).
pub fn filter_names(root: &toml::Table) -> Vec<(String, bool)> {
    let Some(filters) = root.get("filters").and_then(Value::as_table) else {
        return Vec::new();
    };
    filters
        .iter()
        .map(|(name, val)| {
            let disabled = val.get("disabled").and_then(Value::as_bool).unwrap_or(false);
            (name.clone(), disabled)
        })
        .collect()
}

/// Records which `[plugin.zygo-shaping]` filter names came from `higher` rather than lower layers.
pub fn overridden_filter_names(higher: &toml::Table) -> BTreeSet<String> {
    higher.get("filters").and_then(Value::as_table).map(|t| t.keys().cloned().collect()).unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFilter {
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    #[allow(dead_code)]
    description: String,
    commands: Option<Vec<RawCommand>>,
    #[serde(default)]
    exclude_flags: Vec<String>,
    confirm_summary: Option<Vec<String>>,
    #[serde(default)]
    keep_sections: Vec<RawKeepSection>,
    hide_lines: Option<Vec<String>>,
    note_label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommand {
    program: String,
    subcommands: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKeepSection {
    start: String,
    end: RawKeepEnd,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawKeepEnd {
    Word(String),
    Pattern(RawEndPattern),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEndPattern {
    pattern: String,
}

fn valid_filter_name(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=32).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn valid_note_label(label: &str) -> bool {
    let b = label.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b' ' || c == b'-')
}

fn check_regex(label: &str, name: &str, field: &str, pattern: &str, whole_line: bool) -> Result<(), String> {
    let escaped_name = esc(name);
    if pattern.is_empty() {
        return Err(format!("{label}: filters.{escaped_name}.{field}: empty regular expression"));
    }
    if let Err(e) = RegexBuilder::new(pattern).size_limit(MAX_REGEX_SIZE).build() {
        return Err(format!("{label}: filters.{escaped_name}.{field}: {}", regex_error(pattern, &e)));
    }
    if whole_line {
        let wrapped = format!("^(?:{pattern})$");
        if let Err(e) = RegexBuilder::new(&wrapped).size_limit(MAX_REGEX_SIZE).build() {
            return Err(format!("{label}: filters.{escaped_name}.{field}: {}", regex_error(&wrapped, &e)));
        }
    }
    Ok(())
}

fn validate_filter_entry(label: &str, name: &str, val: &Value) -> Result<(), String> {
    let escaped_name = esc(name);
    if !valid_filter_name(name) {
        return Err(format!("{label}: filters.{escaped_name}: must match ^[a-z0-9][a-z0-9-]{{0,31}}$"));
    }
    if PLACED_NAMES.contains(&name) {
        return Err(format!("{label}: filters.{escaped_name}: cannot shadow a placed runner or dedup step"));
    }
    if !val.is_table() {
        return Err(format!("{label}: filters.{escaped_name}: must be a TOML table"));
    }
    let raw: RawFilter = val.clone().try_into().map_err(|e: toml::de::Error| format!("{label}: filters.{escaped_name}: {}", esc(e.message())))?;

    for (i, flag) in raw.exclude_flags.iter().enumerate() {
        if flag.is_empty() || flag.chars().any(char::is_whitespace) {
            return Err(format!("{label}: filters.{escaped_name}.exclude_flags[{i}]: must be a non-empty flag without whitespace"));
        }
    }

    match &raw.commands {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("{label}: filters.{escaped_name}.commands: must not be empty"));
            }
            for (i, cmd) in list.iter().enumerate() {
                if cmd.program.is_empty() || cmd.program.contains('/') || cmd.program.chars().any(char::is_whitespace) {
                    return Err(format!(
                        "{label}: filters.{escaped_name}.commands[{i}].program: must be a bare executable name without '/' or whitespace"
                    ));
                }
                if let Some(subs) = &cmd.subcommands {
                    if subs.is_empty() {
                        return Err(format!("{label}: filters.{escaped_name}.commands[{i}].subcommands: must not be empty"));
                    }
                    for (j, s) in subs.iter().enumerate() {
                        if s.is_empty() || s.trim() != s || s.split_ascii_whitespace().next().is_none() {
                            return Err(format!("{label}: filters.{escaped_name}.commands[{i}].subcommands[{j}]: must be non-empty and trimmed"));
                        }
                    }
                }
            }
        }
        None if raw.disabled => {}
        None => return Err(format!("{label}: filters.{escaped_name}: missing required field commands")),
    }

    match &raw.confirm_summary {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("{label}: filters.{escaped_name}.confirm_summary: must not be empty"));
            }
            for (i, pat) in list.iter().enumerate() {
                check_regex(label, name, &format!("confirm_summary[{i}]"), pat, true)?;
            }
        }
        None if raw.disabled => {}
        None => return Err(format!("{label}: filters.{escaped_name}: missing required field confirm_summary")),
    }

    for (i, ks) in raw.keep_sections.iter().enumerate() {
        check_regex(label, name, &format!("keep_sections[{i}].start"), &ks.start, false)?;
        match &ks.end {
            RawKeepEnd::Word(w) => match w.as_str() {
                "blank_line" | "eof" => {}
                _ => {
                    return Err(format!(
                        "{label}: filters.{escaped_name}.keep_sections[{i}].end: must be \"blank_line\", \"eof\", or {{ pattern = \"...\" }}"
                    ));
                }
            },
            RawKeepEnd::Pattern(p) => {
                check_regex(label, name, &format!("keep_sections[{i}].end.pattern"), &p.pattern, false)?;
            }
        }
    }

    match &raw.hide_lines {
        Some(list) => {
            if list.is_empty() && !raw.disabled {
                return Err(format!("{label}: filters.{escaped_name}.hide_lines: must not be empty"));
            }
            for (i, pat) in list.iter().enumerate() {
                check_regex(label, name, &format!("hide_lines[{i}]"), pat, true)?;
            }
        }
        None if raw.disabled => {}
        None => return Err(format!("{label}: filters.{escaped_name}: missing required field hide_lines")),
    }

    match &raw.note_label {
        Some(note) if !valid_note_label(note) => {
            return Err(format!("{label}: filters.{escaped_name}.note_label: must match ^[a-z][a-z0-9 -]{{0,31}}$"));
        }
        Some(_) => {}
        None if raw.disabled => {}
        None => return Err(format!("{label}: filters.{escaped_name}: missing required field note_label")),
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"schema_version = 1

[filters.my-build]
description = "compact make output"
commands = [{ program = "make", subcommands = ["all", "check test"] }]
exclude_flags = ["--verbose"]
confirm_summary = ["^build ok$"]
keep_sections = [
  { start = "^===", end = "blank_line" },
  { start = "^TAIL:", end = "eof" },
  { start = "^BEGIN", end = { pattern = "^END" } },
]
hide_lines = ["^compiling "]
note_label = "build step"
"#;

    #[test]
    fn valid_empty_and_full_schemas_parse_and_round_trip() {
        assert!(validate_filters_toml("filters.toml", "  # only a comment\n").unwrap().is_empty());
        let tbl = validate_filters_toml("filters.toml", SAMPLE).unwrap();
        let serialized = toml::to_string(&tbl).unwrap();
        let reparsed = validate_filters_toml("filters.toml", &serialized).unwrap();
        assert_eq!(tbl, reparsed);
        assert_eq!(filter_names(&tbl), vec![("my-build".to_string(), false)]);
    }

    #[test]
    fn rejects_placed_names_unknown_fields_bad_regex_and_oversized_nfa() {
        for placed in PLACED_NAMES {
            let doc = format!(
                "schema_version = 1\n[filters.{placed}]\ncommands = [{{ program = \"echo\" }}]\nconfirm_summary = [\"ok\"]\nhide_lines = [\"x\"]\nnote_label = \"ok\"\n"
            );
            assert!(validate_filters_toml("filters.toml", &doc).is_err(), "{placed} should fail");
        }
        let secret = "sk-ant-secret-do-not-leak";
        let bad_re = format!(
            "schema_version = 1\n[filters.bad]\ncommands = [{{ program = \"make\" }}]\nconfirm_summary = [\"[{secret}\"]\nhide_lines = [\"x\"]\nnote_label = \"ok\"\n"
        );
        let err = validate_filters_toml("filters.toml", &bad_re).unwrap_err();
        assert!(!err.contains(secret), "regex error must not echo raw pattern (C3): {err}");

        let huge_re = "schema_version = 1\n[filters.huge]\ncommands = [{ program = \"make\" }]\nconfirm_summary = [\"a{1000}{100}\"]\nhide_lines = [\"x\"]\nnote_label = \"ok\"\n";
        let err = validate_filters_toml("filters.toml", huge_re).unwrap_err();
        assert!(err.contains("limit") || err.contains("too big"), "{err}");

        let unknown = "schema_version = 1\nextra_top = 1\n";
        assert!(validate_filters_toml("filters.toml", unknown).is_err());

        let unknown_end =
            "schema_version = 1\n[filters.bad]\ncommands = [{ program = \"make\" }]\nconfirm_summary = [\"ok\"]\nhide_lines = [\"x\"]\nnote_label = \"ok\"\nkeep_sections = [{ start = \"^a\", end = \"never\" }]\n";
        assert!(validate_filters_toml("filters.toml", unknown_end).is_err());

        let disabled_ok = "schema_version = 1\n[filters.off]\ndisabled = true\n";
        let tbl = validate_filters_toml("filters.toml", disabled_ok).unwrap();
        assert_eq!(filter_names(&tbl), vec![("off".to_string(), true)]);
    }

    #[test]
    fn merged_shaping_plugin_table_gives_user_over_repo_over_base_and_replaces_whole_entries() {
        let base = validate_filters_toml(
            "base",
            r#"schema_version = 1
[filters.shared]
commands = [{ program = "make" }]
confirm_summary = ["^ok$"]
hide_lines = ["^a "]
note_label = "base"

[filters.base-only]
commands = [{ program = "ant" }]
confirm_summary = ["^ok$"]
hide_lines = ["^b "]
note_label = "base"
"#,
        )
        .unwrap();
        let repo = validate_filters_toml(
            "repo",
            r#"schema_version = 1
[filters.shared]
commands = [{ program = "make" }]
confirm_summary = ["^ok$"]
hide_lines = ["^r "]
note_label = "repo"

[filters.repo-only]
commands = [{ program = "just" }]
confirm_summary = ["^ok$"]
hide_lines = ["^c "]
note_label = "repo"
"#,
        )
        .unwrap();
        let user = validate_filters_toml(
            "user",
            r#"schema_version = 1
[filters.shared]
disabled = true

[filters.user-only]
commands = [{ program = "rake" }]
confirm_summary = ["^ok$"]
hide_lines = ["^u "]
note_label = "user"
"#,
        )
        .unwrap();

        let merged = merged_shaping_plugin_table(Some(&user), Some(&repo), Some(&base));
        let filters = merged["filters"].as_table().unwrap();
        // Whole entry replacement: `shared` in user has ONLY `disabled = true`, no stale repo/base keys.
        let shared = filters["shared"].as_table().unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared["disabled"].as_bool(), Some(true));
        assert!(filters.contains_key("user-only"));
        assert!(filters.contains_key("repo-only"));
        assert!(filters.contains_key("base-only"));
        assert!(validate_filters_table("merged", &merged).is_ok());
        assert!(merged_shaping_plugin_table(None, None, None).is_empty());
    }
}
