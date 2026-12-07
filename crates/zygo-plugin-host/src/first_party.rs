//! The first-party identity of a plugin (review R3, R4, D64): the host grants that go beyond PH§6.6 for a moved
//! first-party plugin (the session files of `session-files`, D64; the right `work_units`, D32) and the core's calls to
//! a plugin of the default set by name are given to the identity of that plugin, never to its bare name: the marketplace `zygo` and the code digest that the binary
//! pre-approves for that plugin (the pin file compiled into `zygo-config`, MK§6.5: `zygo_config::marketplace_pin::builtin`).
//! A build with no pin file has no first-party digest. A plugin of the same name from another marketplace, or from `zygo` with
//! another digest, is not first-party.
//!
//! In a test build (feature `test-support`) the local test marketplace of the built default set
//! (`zygo_plugins::testing::MARKETPLACE`) is first-party too, with any digest: its plugins are built from `plugins/`
//! in the test run, so their digests are not the pinned ones.

/// The marketplace of the first-party plugins.
pub const MARKETPLACE: &str = "zygo";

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

use zygo_config::marketplace_pin::{self, Pin};

/// The pinned digest of the first-party plugin `name` in `pin`.
fn digest_in<'a>(pin: &'a Pin, name: &str) -> Option<&'a str> {
    pin.approvals.iter().find(|(p, _)| p == name).map(|(_, d)| d.as_str())
}

/// The pinned digest of the first-party plugin `name`, if the binary pre-approves one (the pin file of the build).
pub fn pinned_digest(name: &str) -> Option<&'static str> {
    digest_in(marketplace_pin::builtin()?, name)
}

fn identity(pin: Option<&Pin>, marketplace: &str, name: &str, digest: &str) -> bool {
    marketplace == MARKETPLACE && !digest.is_empty() && pin.and_then(|p| digest_in(p, name)) == Some(digest)
}

/// Whether the plugin `name` of `marketplace` with the code digest `digest` is the first-party plugin of that name.
pub fn is_first_party(marketplace: &str, name: &str, digest: &str) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if marketplace == TEST_MARKETPLACE {
        return true;
    }
    identity(marketplace_pin::builtin(), marketplace, name, digest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin() -> Pin {
        Pin {
            git_ref: "v1.0.0".into(),
            commit: "a".repeat(40),
            approvals: vec![("zygo-work".into(), "11".repeat(32)), ("zygo-mail".into(), "22".repeat(32))],
        }
    }

    #[test]
    fn the_identity_is_the_marketplace_and_the_pinned_digest() {
        let p = pin();
        let d = digest_in(&p, "zygo-work").unwrap();
        assert!(identity(Some(&p), "zygo", "zygo-work", d));
        assert!(!identity(Some(&p), "aaa", "zygo-work", d), "another marketplace");
        assert!(!identity(Some(&p), "act101", "zygo-work", d), "the old marketplace name");
        assert!(!identity(Some(&p), "zygo", "zygo-work", "digest-zygo-work"), "another digest");
        assert!(!identity(Some(&p), "zygo", "zygo-mail", d), "the digest of another plugin");
        assert!(!identity(Some(&p), "zygo", "zygo-work", ""));
    }

    #[test]
    fn a_build_with_no_pin_has_no_first_party_digest() {
        assert!(!identity(None, "zygo", "zygo-work", &"11".repeat(32)));
    }
}
