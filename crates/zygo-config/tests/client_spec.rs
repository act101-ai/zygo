//! `zygo-config` reads the client descriptor (K§6.1.2 concern 1): the minimum versions and `Dialect` from core.

use semver::Version;
use serde_json::json;
use zygo_config::builtin::{below_refusal, min_agent_version};
use zygo_config::{load_with_builtin, LoadContext};
use zygo_core::paths::Paths;
use zygo_core::{Agent, Dialect};

#[test]
fn min_agent_version_reads_the_descriptor() {
    for a in Agent::ALL {
        assert_eq!(min_agent_version(a), Version::parse(a.spec().min_version).unwrap(), "{a}");
    }
    assert_eq!(min_agent_version("claude-code".parse().unwrap()), Version::new(2, 1, 332));
    assert_eq!(min_agent_version("opencode".parse().unwrap()), Version::new(2, 4, 3));
}

/// OC-9, V§6.5: `below_refusal` reads `refuse_below`; a prerelease of it is below it; a client with none refuses none.
#[test]
fn oc2_version_below_refusal_reads_refuse_below() {
    let o = "opencode".parse::<Agent>().unwrap().spec();
    for (v, below) in [("1.19.6", true), ("2.0.0-beta.1", true), ("2.0.0", false), ("2.4.3", false)] {
        assert_eq!(below_refusal(o, &Version::parse(v).unwrap()), below, "{v}");
    }
    assert!(!below_refusal(Agent::DEFAULT.spec(), &Version::new(0, 0, 1)));
}

/// A user config file with each dialect name, read by the config loader, gives the `zygo_core::Dialect` values; the
/// loaded value written back as JSON keeps its name.
#[test]
fn config_dialects_load_as_the_core_dialect() {
    let d = tempfile::tempdir().unwrap();
    let config_file = d.path().join("config.toml");
    std::fs::write(
        &config_file,
        "[[model]]\nid = \"m\"\n[[model.route]]\nprovider = \"p\"\nupstream_model = \"u\"\n[provider.p]\n\
         base_url = \"https://p.example.invalid\"\ndialects = [\"anthropic\", \"openai\", \"openai-chat\"]\n",
    )
    .unwrap();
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
    let m = load_with_builtin(&LoadContext { paths, repo: None, team: None }, toml::Table::new()).unwrap();
    let got: Vec<Dialect> = m.config.catalog.0[0].provider[0].dialects.clone();
    assert_eq!(got, [Dialect::Anthropic, Dialect::Openai, Dialect::OpenaiChat]);
    assert_eq!(serde_json::to_value(&got).unwrap(), json!(["anthropic", "openai", "openai-chat"]));
}
