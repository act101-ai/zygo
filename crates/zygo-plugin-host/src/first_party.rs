//! The first-party identity of a plugin (review R3, R4, D64): the host grants that go beyond PH§6.6 for a moved
//! first-party plugin (the session files of `session-files`, D64; the right `work_units`, D32) and the core's calls to
//! a plugin of the default set by name are given to the identity of that plugin, never to its bare name: the marketplace `zygo` and the code digest that the binary
//! pre-approves for that plugin (the pin file compiled into `zygo-config`, MK§6.5: `zygo_config::marketplace_pin::builtin`).
//! A legacy plugin `act101:<p>` of the moved set is first-party by the digest of the last built-in act101 pin (`LEGACY`).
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

/// The one plugin that gets `probe.idle` (PH 1.3.0), as its first-party identity: the wake of the mail sync.
pub const IDLE: &str = "zygo-mail";

/// The first-party plugin that owns a hook that the core routes by name (D64): `role-guard` and `work` go to
/// `zygo-work`, `workspace` to `zygo-workspace`. `None` for any other hook name.
pub fn hook_owner(hook: &str) -> Option<&'static str> {
    match hook {
        "role-guard" | "work" => Some(WORK_UNITS),
        "workspace" => Some("zygo-workspace"),
        _ => None,
    }
}

/// The code digests of the moved plugins as the last built-in act101 pin (marketplace `act101` at v2.9.13, commit
/// `dc754c2dcdddf73c11dde5999c5231aff55d32d5`, zygo 0.6.6) shipped them (MK§6.8). Source: the digest function of the
/// pin (`zygo_plugins::builtin::render_approved`, the `pin_digests` example) run on a clone of
/// the repository of `zygo_config::legacy::ENTRY_SOURCE` at that tag; each value equals the digest in the install record of the plugin store
/// of a session launched by zygo 0.6.6. `structured-dialog` is not here: it is a plugin of another repository, the clone
/// has no digest for it, and it runs no code in the plugin host.
const LEGACY: &[(&str, &str)] = &[
    ("act-lite", "6842d15c7015bf0f9092f9b879775a8e22b4c0610ca45bf4bce26393e112e32e"),
    ("zygo-compact", "65c2a7eeb0762a0668c661f9b79d58760e61851162220cdfc177a5994b0a4f71"),
    ("zygo-hud", "05651eb101525b0ee2f135b353cf50f7c4f33633328823863a9dad01be30e019"),
    ("zygo-shaping", "7f4c4781b26ecef05cc1872d02a925630a330867d34cccb36530914c70dae339"),
    ("zygo-mail", "50e6934dddfeeded44712d9dfb66952b7e0c30995e612ec0827a5f6d20da70d5"),
    ("zygo-workspace", "289f968dee0fcdcb0d04f0cfd9eeb3735af4512fc495451ff91fd444184f4b49"),
    ("zygo-work", "3556b5ed47c38e55b54059c47e8c24b8aa7b60d1e3e19970ce039673a46afa60"),
];

/// The digest of the legacy plugin `name` in the table of the act101 pin v2.9.13.
pub fn legacy_digest(name: &str) -> Option<&'static str> {
    LEGACY.iter().find(|(p, _)| *p == name).map(|(_, d)| *d)
}

/// A legacy plugin `act101:<name>` is first-party as `zygo:<name>` by digest only (MK§6.8, D29): `name` is a moved
/// plugin and `digest` is its digest in [`LEGACY`].
fn legacy_identity(marketplace: &str, name: &str, digest: &str) -> bool {
    marketplace == zygo_config::legacy::LEGACY_MARKETPLACE
        && zygo_config::legacy::MOVED.contains(&name)
        && !digest.is_empty()
        && legacy_digest(name) == Some(digest)
}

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
    identity(marketplace_pin::builtin(), marketplace, name, digest) || legacy_identity(marketplace, name, digest)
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
