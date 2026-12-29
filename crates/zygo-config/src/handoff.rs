//! Resolution of the handoff threshold.

/// Resolve raw values from lowest to highest precedence. Invalid values are skipped.
pub fn resolve_handoff(values: &[(&str, &str)]) -> (Option<u64>, Vec<String>) {
    let mut result = None;
    let mut warnings = Vec::new();
    for (layer, value) in values {
        if *value == "off" {
            result = None;
        } else if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
            match value.parse::<u64>() {
                Ok(n) if n > 0 => result = Some(n),
                _ => warnings.push(format!("{layer}: invalid handoff threshold; skipped")),
            }
        } else {
            warnings.push(format!("{layer}: invalid handoff threshold; skipped"));
        }
    }
    (result, warnings)
}

/// Drop invalid raw settings before layers merge, so a bad higher value cannot hide a lower value.
pub(crate) fn sanitize(table: &mut toml::Table, layer: &str) -> Vec<String> {
    fn one(table: &mut toml::Table, path: &str, warnings: &mut Vec<String>) {
        if let Some(value) = table.get("handoff") {
            let valid = value.as_str().is_some_and(|s| resolve_handoff(&[(path, s)]).1.is_empty());
            if !valid {
                table.remove("handoff");
                warnings.push(format!("{path}: invalid handoff threshold; skipped"));
            }
        }
    }
    let mut warnings = Vec::new();
    if let Some(user) = table.get_mut("user").and_then(toml::Value::as_table_mut) {
        one(user, &format!("{layer}.user.handoff"), &mut warnings);
    }
    if let Some(profiles) = table.get_mut("profile").and_then(toml::Value::as_table_mut) {
        for (name, profile) in profiles {
            if let Some(profile) = profile.as_table_mut() {
                one(profile, &format!("{layer}.profile.{name}.handoff"), &mut warnings);
            }
        }
    }
    if let Some(loadouts) = table.get_mut("loadout").and_then(toml::Value::as_table_mut) {
        for (name, loadout) in loadouts {
            if let Some(windows) = loadout.get_mut("window").and_then(toml::Value::as_array_mut) {
                for (wi, window) in windows.iter_mut().enumerate() {
                    if let Some(panes) = window.get_mut("pane").and_then(toml::Value::as_array_mut) {
                        for (pi, pane) in panes.iter_mut().enumerate() {
                            if let Some(pane) = pane.as_table_mut() {
                                one(pane, &format!("{layer}.loadout.{name}.window[{wi}].pane[{pi}].handoff"), &mut warnings);
                            }
                        }
                    }
                }
            }
        }
    }
    warnings
}
