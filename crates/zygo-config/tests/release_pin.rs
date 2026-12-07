//! The record of premise MK-P1 (MK§8, MK§10): the asset of the prerelease run parses for the version of the recorded
//! tag and holds a digest for each `default_on` plugin with code. The remote check is in `scripts/accept/MK-6.sh`.

use std::path::PathBuf;
use zygo_config::marketplace_pin::{default_on, parse, NO_CODE};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/zygo-marketplace")
}

fn record() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(dir().join("MK-P1.json")).unwrap()).unwrap()
}

fn recorded_version() -> String {
    let tag = record()["zygo_tag"].as_str().unwrap().to_string();
    tag.strip_prefix('v').expect("the tag starts with v").to_string()
}

#[test]
fn the_recorded_asset_parses_for_the_version_of_the_recorded_tag() {
    let text = std::fs::read_to_string(dir().join("marketplace-pin.toml")).unwrap();
    let pin = parse(&text, &recorded_version()).unwrap();
    let rec = record();
    assert_eq!(pin.git_ref, rec["zygo_tag"].as_str().unwrap());
    assert_eq!(pin.commit, rec["marketplace_commit"].as_str().unwrap());
}

#[test]
fn the_recorded_asset_holds_a_digest_for_each_default_on_plugin_with_code() {
    let text = std::fs::read_to_string(dir().join("marketplace-pin.toml")).unwrap();
    let pin = parse(&text, &recorded_version()).unwrap();
    let want: Vec<String> = default_on().iter().filter(|p| !NO_CODE.contains(&p.as_str())).cloned().collect();
    assert!(!want.is_empty());
    for name in want {
        let found = pin.approvals.iter().find(|(n, _)| *n == name);
        let digest = &found.unwrap_or_else(|| panic!("no digest for {name}")).1;
        assert_eq!(digest.len(), 64, "{name}");
    }
}
