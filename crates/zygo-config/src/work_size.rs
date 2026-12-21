//! Resolve the optional repository work-size selector.

use crate::{
    layers::{Layer, Merged},
    profile::Profile,
};

/// The selector is `none` or a three-part definition ID.
pub fn valid_selector(text: &str) -> bool {
    if text == "none" {
        return true;
    }
    let parts: Vec<_> = text.split(':').collect();
    parts.len() == 3
        && parts.iter().all(|s| {
            (1..=64).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !s.starts_with('-')
                && !s.ends_with('-')
                && !s.contains("--")
        })
}

/// Resolve the highest valid value only after the repository opts in.
pub fn resolve_work_size(
    cfg: &Merged,
    profile: Option<&Profile>,
    pane: Option<&toml::Value>,
    flag: Option<&str>,
    session: Option<&str>,
) -> (Option<String>, Vec<String>) {
    let mut values = Vec::new();
    let mut opted_in = false;
    let mut repo_warning = None;
    for (layer, table) in cfg.output_style_layers() {
        if layer == Layer::Repository {
            if let Some(value) = table.get("plugins").and_then(|v| v.get("work_size")) {
                match value.as_str() {
                    Some("none") => {
                        opted_in = false;
                    }
                    Some(text) if valid_selector(text) => {
                        opted_in = true;
                        values.push(("plugins.work_size".to_string(), value.clone()));
                    }
                    _ => {
                        opted_in = false;
                        repo_warning = Some("zygo: plugins.work_size ignored: must be none or a qualified work size id".to_string());
                    }
                }
            }
        } else if let Some(value) = table.get("user").and_then(|v| v.get("work_size")) {
            values.push((format!("{}.user.work_size", layer.name()), value.clone()));
        }
    }
    if !opted_in {
        return (None, repo_warning.into_iter().collect());
    }
    if let Some(value) = profile.and_then(|p| p.work_size.as_ref()) {
        values.push(("profile.work_size".into(), value.clone()));
    }
    if let Some(value) = pane {
        values.push(("pane.work_size".into(), value.clone()));
    }
    for (key, value) in [("flag.work_size", flag), ("session.work_size", session)] {
        if let Some(value) = value {
            values.push((key.into(), toml::Value::String(value.into())));
        }
    }
    let mut warnings = Vec::new();
    for (key, value) in values.into_iter().rev() {
        if let Some(text) = value.as_str().filter(|s| valid_selector(s)) {
            return ((text != "none").then(|| text.to_string()), warnings);
        }
        warnings.push(format!("zygo: {key} ignored: must be none or a qualified work size id"));
    }
    (None, warnings)
}
