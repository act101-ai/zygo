//! Resolve scoped per-role reasoning effort (D15, D17).

use std::collections::BTreeMap;

use zygo_core::role_effort::{is_builtin_role, RoleEffort, BUILTIN_ROLES};

use crate::layers::{seg, Layer, Merged};
use crate::profile::Profile;

pub const ROLE_EFFORT_TABLE_MESSAGE: &str = "must be a table mapping built-in role names to low, medium or high";
pub const ROLE_EFFORT_VALUE_MESSAGE: &str = "must be low, medium or high";
pub const ROLE_EFFORT_UNKNOWN_ROLE_MESSAGE: &str = "not a built-in role";

/// Higher-priority per-role effort overrides supplied by pane, launch flags, and session overrides (D17).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoleEffortOverrides {
    pub pane: Option<toml::Value>,
    pub launch: BTreeMap<String, toml::Value>,
    pub session: BTreeMap<String, toml::Value>,
}

/// Parses a single TOML value as a valid [`RoleEffort`].
pub fn parse_effort(value: &toml::Value) -> Option<RoleEffort> {
    value.as_str()?.parse().ok()
}

fn apply_entry(resolved: &mut BTreeMap<String, RoleEffort>, warnings: &mut Vec<String>, label: &str, role: &str, value: &toml::Value) {
    if !is_builtin_role(role) {
        warnings.push(format!("zygo: {label}.{} ignored: {ROLE_EFFORT_UNKNOWN_ROLE_MESSAGE}", zygo_core::esc(role)));
        return;
    }
    if resolved.contains_key(role) {
        return;
    }
    match parse_effort(value) {
        Some(effort) => {
            resolved.insert(role.to_string(), effort);
        }
        None => {
            warnings.push(format!("zygo: {label}.{} ignored: {ROLE_EFFORT_VALUE_MESSAGE}", zygo_core::esc(role)));
        }
    }
}

fn apply_value(resolved: &mut BTreeMap<String, RoleEffort>, warnings: &mut Vec<String>, label: &str, value: &toml::Value) {
    match value.as_table() {
        Some(table) => {
            for (role, entry) in table {
                apply_entry(resolved, warnings, label, role, entry);
            }
        }
        None => {
            if resolved.len() < BUILTIN_ROLES.len() {
                warnings.push(format!("zygo: {label} ignored: {ROLE_EFFORT_TABLE_MESSAGE}"));
            }
        }
    }
}

/// Resolves effective reasoning effort independently for every built-in role (D15, D17).
///
/// Precedence (lowest to highest): built-in defaults (`medium`, except `triage` = `high`),
/// team `[user.role_effort]`, user `[user.role_effort]`, applied profile `role_effort`,
/// pane `role_effort`, launch overrides, session overrides.
///
/// Original team/user tables are read so a partial map cannot erase other roles and a bad
/// value falls back to the next lower layer. Repository settings are never read.
pub fn resolve_role_effort(
    cfg: &Merged,
    applied_profile: Option<&Profile>,
    overrides: RoleEffortOverrides,
) -> (BTreeMap<String, RoleEffort>, Vec<String>) {
    let mut resolved = BTreeMap::new();
    let mut warnings = Vec::new();

    for (role, value) in &overrides.session {
        apply_entry(&mut resolved, &mut warnings, "session.role_effort", role, value);
    }
    for (role, value) in &overrides.launch {
        apply_entry(&mut resolved, &mut warnings, "flag.role_effort", role, value);
    }
    if let Some(pane) = &overrides.pane {
        apply_value(&mut resolved, &mut warnings, "pane.role_effort", pane);
    }
    if let Some(profile) = applied_profile
        && let Some(value) = &profile.role_effort
    {
        let label = format!("profile.{}.role_effort", seg(&profile.name));
        apply_value(&mut resolved, &mut warnings, &label, value);
    }
    for (layer, table) in cfg.role_effort_layers().into_iter().rev() {
        if let Some(value) = table.get("user").and_then(|v| v.get("role_effort")) {
            let label = match layer {
                Layer::Team => "team.user.role_effort",
                _ => "user.role_effort",
            };
            apply_value(&mut resolved, &mut warnings, label, value);
        }
    }

    for role in BUILTIN_ROLES {
        resolved.entry(role.to_string()).or_insert_with(|| RoleEffort::default_for(role));
    }

    (resolved, warnings)
}
