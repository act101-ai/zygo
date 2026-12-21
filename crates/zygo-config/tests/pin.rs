//! The pin of the built-in marketplace `zygo` (MK§6.5, D17): the parse of the pin file and each refusal, the ref
//! of the built-in layer, and the rule that a user entry `zygo` cannot change the built-in source. The compile-in
//! of the file (`ZYGO_MARKETPLACE_PIN`, `ZYGO_REQUIRE_PIN`) is checked by `scripts/accept/MK-2.sh`.

use zygo_config::marketplace_pin::{default_on, parse, pinned_names, PinError, EXTERNAL, NO_CODE};
use zygo_config::{builtin, load, LoadContext};
use zygo_core::paths::Paths;

const VERSION: &str = "0.6.7";

fn commit() -> String {
    "ab".repeat(20)
}

fn digest(n: usize) -> String {
    format!("{n:02x}").repeat(32)
}

/// The text of a pin file for `VERSION`, one block for each name of `pinned_names()`, except those in `skip`.
fn text_with(git_ref: &str, commit: &str, skip: &[&str]) -> String {
    let mut t = format!("# Written by pin_digests. Do not edit.\nref = \"{git_ref}\"\ncommit = \"{commit}\"\n");
    for (i, p) in pinned_names().iter().enumerate() {
        if !skip.contains(&p.as_str()) {
            t.push_str(&format!("\n[[approval]]\nmarketplace = \"zygo\"\nplugin = \"{p}\"\ndigest = \"{}\"\n", digest(i + 1)));
        }
    }
    t
}

fn good() -> String {
    text_with("v0.6.7", &commit(), &[])
}

#[test]
fn pin_parse_reads_the_ref_the_commit_and_each_digest() {
    let p = parse(&good(), VERSION).unwrap();
    assert_eq!((p.git_ref.as_str(), p.commit.as_str()), ("v0.6.7", commit().as_str()));
    let names: Vec<&str> = p.approvals.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["zygo-compact", "zygo-hud", "zygo-shaping", "zygo-mail", "zygo-workspace", "zygo-work"]);
    assert_eq!(p.approvals[0].1, digest(1));
}

#[test]
fn pin_parse_takes_a_prerelease_version() {
    let t = text_with("v1.0.0-rc.1", &commit(), &[]);
    assert!(parse(&t, "1.0.0-rc.1").is_ok());
    assert!(matches!(parse(&t, "1.0.0"), Err(PinError::Ref { .. })));
}

#[test]
fn pin_parse_needs_no_digest_for_a_plugin_without_code() {
    assert!(NO_CODE.contains(&"zygo"));
    assert!(!good().contains("plugin = \"zygo\"\n"));
    assert!(parse(&good(), VERSION).is_ok());
}

#[test]
fn pin_parse_refuses_a_ref_other_than_v_version() {
    for r in ["v0.6.6", "0.6.7", "main", "v0.6.7-rc.1", ""] {
        let e = parse(&text_with(r, &commit(), &[]), VERSION).unwrap_err();
        assert_eq!(e, PinError::Ref { found: r.into(), want: "v0.6.7".into() }, "{r}");
    }
    assert!(matches!(parse(&good().replace("ref = ", "tag = "), VERSION), Err(PinError::Malformed(_))));
}

#[test]
fn pin_parse_refuses_a_commit_that_is_not_40_hex_characters() {
    for c in ["", "abc123", &"a".repeat(39), &"a".repeat(41), &"g".repeat(40), &"A".repeat(40)] {
        let e = parse(&text_with("v0.6.7", c, &[]), VERSION).unwrap_err();
        assert_eq!(e, PinError::Commit(c.into()), "{c}");
    }
    assert!(matches!(parse(&good().replace("commit = ", "sha = "), VERSION), Err(PinError::Malformed(_))));
}

#[test]
fn pin_parse_refuses_a_missing_digest_of_a_plugin_with_code() {
    for p in pinned_names() {
        let e = parse(&text_with("v0.6.7", &commit(), &[&p]), VERSION).unwrap_err();
        assert_eq!(e, PinError::Missing(p.clone()), "{p}");
    }
}

#[test]
fn pin_parse_needs_no_block_for_an_external_plugin() {
    assert_eq!(EXTERNAL, ["act-lite"]);
    assert!(!good().contains("plugin = \"act-lite\""));
    assert!(parse(&good(), VERSION).is_ok());
}

#[test]
fn pin_parse_takes_a_block_of_an_external_plugin() {
    let t = format!("{}\n[[approval]]\nmarketplace = \"zygo\"\nplugin = \"act-lite\"\ndigest = \"{}\"\n", good(), digest(9));
    let p = parse(&t, VERSION).unwrap();
    assert!(p.approvals.iter().any(|(n, d)| n == "act-lite" && *d == digest(9)));
}

#[test]
fn pinned_names_are_the_default_on_names_that_the_pin_holds() {
    let pinned = pinned_names();
    for n in NO_CODE.iter().chain(EXTERNAL) {
        assert!(!pinned.iter().any(|p| p == n), "{n}");
    }
    let want: Vec<String> = default_on().into_iter().filter(|p| !NO_CODE.contains(&p.as_str()) && !EXTERNAL.contains(&p.as_str())).collect();
    assert_eq!(pinned, want);
    assert!(!pinned.is_empty());
}

/// An entry of the marketplace head is external when its `source` is an object (a git or github source), not a path
/// into the marketplace tree.
#[test]
fn external_is_the_default_on_names_whose_head_entry_is_external() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let head: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("marketplace/marketplace.head.json")).unwrap()).unwrap();
    let on = default_on();
    let want: Vec<&str> = head["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["source"].is_object())
        .map(|e| e["name"].as_str().unwrap())
        .filter(|n| on.iter().any(|o| o == n))
        .collect();
    assert_eq!(EXTERNAL, want.as_slice());
}

#[test]
fn pin_parse_refuses_a_bad_approval_block() {
    let other = good().replacen("marketplace = \"zygo\"", "marketplace = \"act101\"", 1);
    assert!(matches!(parse(&other, VERSION), Err(PinError::Approval(_))), "another marketplace");
    let short = good().replacen(&digest(1), "abcd", 1);
    assert!(matches!(parse(&short, VERSION), Err(PinError::Approval(_))), "a short digest");
    let twice = format!("{}\n[[approval]]\nmarketplace = \"zygo\"\nplugin = \"zygo-compact\"\ndigest = \"{}\"\n", good(), digest(9));
    assert!(matches!(parse(&twice, VERSION), Err(PinError::Approval(_))), "two blocks of one plugin");
    let no_key = good().replacen("plugin = \"zygo-compact\"\n", "", 1);
    assert!(matches!(parse(&no_key, VERSION), Err(PinError::Approval(_))), "a block with no plugin");
}

#[test]
fn pin_parse_refuses_text_that_is_not_a_pin_file() {
    for t in
        ["", "not toml [", "ref = 3\ncommit = \"x\"\n", "approval = 3\nref = \"v0.6.7\"\ncommit = \"abababababababababababababababababababab\"\n"]
    {
        assert!(parse(t, VERSION).is_err(), "{t:?}");
    }
}

#[test]
fn builtin_pin_agrees_with_the_built_in_layer() {
    let m = &builtin::defaults().marketplaces[0];
    assert_eq!(m.git_ref, format!("v{}", env!("CARGO_PKG_VERSION")));
    match zygo_config::marketplace_pin::builtin() {
        Some(p) => {
            assert_eq!(p.git_ref, m.git_ref);
            assert_eq!(m.commit.as_deref(), Some(p.commit.as_str()));
        }
        None => assert_eq!(m.commit, None, "a build with no pin file has no commit"),
    }
}

fn ctx_with(user: &str) -> (tempfile::TempDir, LoadContext) {
    let d = tempfile::tempdir().unwrap();
    let config_file = d.path().join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = Paths {
        config_file,
        cache_dir: d.path().join("cache"),
        data_dir: d.path().join("data"),
        sessions_dir: d.path().join("cache/sessions"),
        marketplaces_dir: d.path().join("cache/marketplaces"),
        plugin_store: d.path().join("data/plugins"),
        approvals_file: d.path().join("data/approvals.toml"),
        usage_db: d.path().join("data/usage.db"),
    };
    (d, LoadContext { paths, repo: None, team: None })
}

#[test]
fn a_user_entry_zygo_cannot_change_the_builtin_source() {
    let built = builtin::defaults().marketplaces.remove(0);
    let user =
        "[[marketplace]]\nname = \"zygo\"\nsource = \"github:other/x\"\nref = \"v9.9.9\"\ncommit = \"ffffffffffffffffffffffffffffffffffffffff\"\n";
    let (_d, c) = ctx_with(user);
    let m = load(&c).unwrap();
    let z = m.config.marketplaces.iter().find(|x| x.name == "zygo").unwrap();
    assert_eq!(z.source, "github:act101-ai/zygo-marketplace");
    assert_eq!((&z.git_ref, &z.commit), (&built.git_ref, &built.commit));
    assert_eq!(m.warnings, ["config: user marketplace[0]: a user entry cannot change the built-in source; ignored"]);
}

#[test]
fn semver_compatibility_policy_handles_major_zero_major_and_prerelease() {
    use zygo_config::layers::{compatible_ref, highest_compatible_above, highest_compatible_tag, next_major_tag, parse_semver_tag};

    assert!(parse_semver_tag("v1.3.0").is_some());
    assert!(parse_semver_tag("0.3.0").is_some());
    assert!(parse_semver_tag("main").is_none());
    assert!(parse_semver_tag(&"a".repeat(40)).is_none());

    for ok in ["v1.3.0", "1.3.1", "v1.4.0", "v1.3.1-alpha.1", "v1.99.0"] {
        assert!(compatible_ref("v1.3.0", ok), "expected {ok} compatible with v1.3.0");
    }
    for bad in ["v1.2.9", "v1.3.0-rc.1", "v2.0.0-alpha.1", "v2.0.0", "main"] {
        assert!(!compatible_ref("v1.3.0", bad), "expected {bad} incompatible with v1.3.0");
    }

    // Major zero stays strictly below 1.0.0 (including prereleases of 1.0.0).
    for ok in ["v0.3.0", "v0.3.1", "v0.4.0", "v0.4.0-beta.1"] {
        assert!(compatible_ref("v0.3.0", ok), "expected {ok} compatible with v0.3.0");
    }
    for bad in ["v0.2.9", "v0.3.0-rc.1", "v1.0.0-alpha.1", "v1.0.0"] {
        assert!(!compatible_ref("v0.3.0", bad), "expected {bad} incompatible with v0.3.0");
    }

    // Prerelease ordering within the eligible major.
    assert!(compatible_ref("v1.3.0-rc.1", "v1.3.0-rc.2"));
    assert!(compatible_ref("v1.3.0-rc.1", "v1.3.0"));
    assert!(compatible_ref("v1.3.0-rc.1", "v1.4.0"));
    assert!(!compatible_ref("v1.3.0-rc.1", "v1.3.0-alpha.1"));
    assert!(!compatible_ref("v1.3.0-rc.1", "v2.0.0-rc.1"));

    let tags: Vec<String> =
        ["v1.2.0", "v1.3.0", "v1.3.1-alpha.1", "v1.3.1", "v1.4.0", "v2.0.0-alpha.1", "v2.0.0", "main"].into_iter().map(String::from).collect();
    assert_eq!(highest_compatible_tag(&tags, "v1.3.0").as_deref(), Some("v1.4.0"));
    assert_eq!(highest_compatible_tag(&tags, "main"), None);
    let cur = parse_semver_tag("v1.3.1").unwrap();
    assert_eq!(highest_compatible_above(&tags, "v1.3.0", &cur).as_deref(), Some("v1.4.0"));
    let max_cur = parse_semver_tag("v1.4.0").unwrap();
    assert_eq!(highest_compatible_above(&tags, "v1.3.0", &max_cur), None);
    assert_eq!(next_major_tag(&tags, "v1.3.0").as_deref(), Some("v2.0.0"));

    let zero_tags: Vec<String> = ["v0.2.0", "v0.3.0", "v0.4.0-rc.1", "v0.4.0", "v1.0.0-alpha.1", "v1.0.0"].into_iter().map(String::from).collect();
    assert_eq!(highest_compatible_tag(&zero_tags, "v0.3.0").as_deref(), Some("v0.4.0"));
    assert_eq!(next_major_tag(&zero_tags, "v0.3.0").as_deref(), Some("v1.0.0"));

    let pre_tags: Vec<String> = ["v1.3.0", "v1.3.1-alpha.1", "v1.3.1-beta.1"].into_iter().map(String::from).collect();
    assert_eq!(highest_compatible_tag(&pre_tags, "v1.3.0").as_deref(), Some("v1.3.1-beta.1"));
}
