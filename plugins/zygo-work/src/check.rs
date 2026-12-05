//! The config check `limits-lead-edit` (FM§6.9; lead quick-edit design L§6.7): the rule of `limits_lead_edit` of
//! `crates/zygo-config/src/check.rs`, moved with the module `lead_edit` (PH-24). Each violation keeps the core config
//! path and text; the host frame gives it to `zygo config check` as `\n<error|warning>\t<path>\t<message>`
//! (`crates/zygo/src/cmd/plugin_verbs.rs` `violation`).

/// The name of the check.
pub const LIMITS_LEAD_EDIT: &str = "limits-lead-edit";

/// The keys of `[limits]` that the check reads, each with its largest value (`zygo_config::schema::LEAD_EDIT_KEYS`,
/// `zygo_core::session_view::LEAD_EDIT_LINES_MAX`, `LEAD_EDIT_FILES_MAX`).
pub const LEAD_EDIT_KEYS: [(&str, u64); 2] = [("lead_edit_lines", 1000), ("lead_edit_files", 50)];

/// The violations of the check `name` on the `[limits]` section `limits` (TOML text; none: the section is absent), in
/// the host frame; none for a name of no check and for a section that does not parse (the core reports a config that
/// does not load).
pub fn check(name: &str, limits: Option<&str>) -> Vec<String> {
    if name != LIMITS_LEAD_EDIT {
        return Vec::new();
    }
    let Some(Ok(table)) = limits.map(|t| t.parse::<toml::Table>()) else { return Vec::new() };
    LEAD_EDIT_KEYS
        .iter()
        .filter(|(key, max)| table.get(*key).and_then(toml::Value::as_integer).is_some_and(|v| v < 0 || v as u64 > *max))
        .map(|(key, max)| format!("\nerror\tlimits.{key}\tmust be 0-{max}"))
        .collect()
}
