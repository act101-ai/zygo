//! The first-party identity of a plugin (review R3, R4, D64): the host grants that go beyond PH§6.6 for a moved
//! first-party plugin (the session files of `session-files`, D64; the right `work_units`, D32) and the core's calls to
//! a plugin of the default set by name are given to the identity of that plugin, never to its bare name: the marketplace `act101` and the code digest that the binary
//! pre-approves for that plugin (`crates/zygo-plugins/data/act101-approved.toml`, written by
//! `scripts/pin-builtin-marketplace.sh`). A plugin of the same name from another marketplace, or from `act101` with
//! another digest, is not first-party.
//!
//! In a test build (feature `test-support`) the local test marketplace of the built default set
//! (`zygo_plugins::testing::MARKETPLACE`) is first-party too, with any digest: its plugins are built from `plugins/`
//! in the test run, so their digests are not the pinned ones.

use std::sync::OnceLock;

/// The marketplace of the first-party plugins.
pub const MARKETPLACE: &str = "act101";

/// The test marketplace of the built default set (`zygo_plugins::testing::MARKETPLACE`).
#[cfg(any(test, feature = "test-support"))]
pub const TEST_MARKETPLACE: &str = "zygo-default-set";

/// The plugins that share files of their session folder with the core at the core's paths (D64): the workspace hook
/// of `zygo-workspace` (`activity.json`, `view.json`, the mail id files, `session.log`; PH-23) and the hooks, guards,
/// tools and verbs of `zygo-work` (the work log `work/`, the plan report, the lead edit files; PH-24). Their `session`
/// root is `plugins-state/<name>` as for every plugin (PH§6.6); only their first-party identity reaches those files,
/// through the host import `session-files`, and never `token`, `url`, `pid` or `settings.json`.
pub const SESSION_FILES: &[&str] = &["zygo-workspace", "zygo-work"];

/// The one plugin that gets the right `work_units` (D32), as its first-party identity.
pub const WORK_UNITS: &str = "zygo-work";

/// The pre-approvals of the binary, as `(plugin, digest)` of marketplace [`MARKETPLACE`].
fn pinned() -> &'static [(String, String)] {
    static PINNED: OnceLock<Vec<(String, String)>> = OnceLock::new();
    PINNED.get_or_init(|| {
        let text = include_str!("../../zygo-plugins/data/act101-approved.toml");
        let Ok(t) = text.parse::<toml::Table>() else { return Vec::new() };
        let rows = t.get("approval").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        rows.iter()
            .filter(|r| r.get("marketplace").and_then(|m| m.as_str()) == Some(MARKETPLACE))
            .filter_map(|r| Some((r.get("plugin")?.as_str()?.to_string(), r.get("digest")?.as_str()?.to_string())))
            .collect()
    })
}

/// The pinned digest of the first-party plugin `name`, if the binary pre-approves one.
pub fn pinned_digest(name: &str) -> Option<&'static str> {
    pinned().iter().find(|(p, _)| p == name).map(|(_, d)| d.as_str())
}

/// Whether the plugin `name` of `marketplace` with the code digest `digest` is the first-party plugin of that name.
pub fn is_first_party(marketplace: &str, name: &str, digest: &str) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if marketplace == TEST_MARKETPLACE {
        return true;
    }
    marketplace == MARKETPLACE && !digest.is_empty() && pinned_digest(name) == Some(digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_is_the_marketplace_and_the_pinned_digest() {
        let d = pinned_digest("zygo-work").expect("zygo-work is pinned");
        assert!(is_first_party("act101", "zygo-work", d));
        assert!(!is_first_party("aaa", "zygo-work", d), "another marketplace");
        assert!(!is_first_party("act101", "zygo-work", "digest-zygo-work"), "another digest");
        assert!(!is_first_party("act101", "zygo-mail", d), "the digest of another plugin");
        assert!(!is_first_party("act101", "zygo-work", ""));
    }
}
