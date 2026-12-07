//! The legacy plugin ids of zygo 0.6.6 and older (marketplace design MK§6.8): the eight plugins that moved from the
//! marketplace `act101` to the marketplace `zygo`, the alias that reads an old id as the new one, and the legacy entry
//! that the one-time rewrite (`zygo_plugins::migrate`) adds for a user who keeps the act101 plugin.

use std::borrow::Cow;

/// The plugins that moved from the marketplace `act101` to the marketplace `zygo`.
pub const MOVED: [&str; 8] =
    ["act-lite", "structured-dialog", "zygo-compact", "zygo-hud", "zygo-shaping", "zygo-mail", "zygo-workspace", "zygo-work"];

/// The marketplace name of a legacy id.
pub const LEGACY_MARKETPLACE: &str = "act101";
/// The marketplace name that holds the moved plugins now.
pub const MARKETPLACE: &str = "zygo";

/// The legacy entry of the marketplace `act101` (MK§6.8): the source and the last built-in pin of zygo 0.6.6.
pub const ENTRY_SOURCE: &str = "github:act101-ai/act101";
pub const ENTRY_REF: &str = "v2.9.13";
pub const ENTRY_COMMIT: &str = "dc754c2dcdddf73c11dde5999c5231aff55d32d5";

/// The text after `act101:` when `id` (a plugin id `<m>:<p>` or a style name `<m>:<p>:<style>`) names a moved plugin
/// of the marketplace `act101`.
fn moved_rest(id: &str) -> Option<&str> {
    let rest = id.strip_prefix(LEGACY_MARKETPLACE)?.strip_prefix(':')?;
    let plugin = rest.split(':').next().unwrap_or(rest);
    MOVED.contains(&plugin).then_some(rest)
}

/// `act101:<moved plugin>` (also with a style part) as `zygo:<moved plugin>`; each other id as it is, also when the
/// user has a marketplace named `act101` (that marketplace keeps each other plugin).
pub fn alias(id: &str) -> Cow<'_, str> {
    match moved_rest(id) {
        Some(rest) => Cow::Owned(format!("{MARKETPLACE}:{rest}")),
        None => Cow::Borrowed(id),
    }
}

/// Whether `id` is a legacy id that [`alias`] changes.
pub fn is_legacy(id: &str) -> bool {
    moved_rest(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_changes_each_moved_plugin_and_no_other_id() {
        for p in MOVED {
            assert_eq!(alias(&format!("act101:{p}")), format!("zygo:{p}"));
            assert!(is_legacy(&format!("act101:{p}")));
        }
        assert_eq!(alias("act101:structured-dialog:fancy"), "zygo:structured-dialog:fancy");
        for same in ["act101:act101", "act101:zygo-hud2", "acme:zygo-hud", "zygo:zygo-hud", "act101", "act101:", "", "act101-x:zygo-hud"] {
            assert_eq!(alias(same), same);
            assert!(!is_legacy(same));
        }
    }
}
