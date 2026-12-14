//! Pins `<model>@<provider>` (auth providers design A§5.3, A-D22): the syntax and the `config check` errors.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use zygo_config::pin::{parse, ModelRef};
use zygo_config::profile::{validate, Profile};
use zygo_config::*;
use zygo_core::paths::Paths;

#[must_use = "the directory is removed when this value drops; bind it"]
struct Cx {
    _d: tempfile::TempDir,
    c: LoadContext,
}

fn ctx(user: &str) -> Cx {
    let d = tempfile::Builder::new().prefix("zygo-ap4-").tempdir().unwrap();
    let p: &Path = d.path();
    let config_file = p.join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = Paths {
        config_file,
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    Cx { c: LoadContext { paths, repo: None, team: None }, _d: d }
}

/// `user` over an empty built-in layer.
fn loaded(user: &str) -> Merged {
    let cx = ctx(user);
    load_with_builtin(&cx.c, toml::Table::new()).unwrap()
}

/// The errors of `check` on [`BASE`] + `user` whose path starts with `role.` or `profile.`.
fn errors(user: &str) -> Vec<String> {
    let text = format!("{BASE}{user}");
    check(&loaded(&text).config)
        .into_iter()
        .filter(|v| v.severity == Severity::Error && (v.path.starts_with("role.") || v.path.starts_with("profile.")))
        .map(|v| v.to_string())
        .collect()
}

/// Two providers; model `m` routes to both, model `solo` to `a` only.
const BASE: &str = r#"
[provider.a]
kind = "api-key"
base_url = "https://a.example.invalid"
dialects = ["anthropic"]

[provider.claude]
kind = "claude"

[[model]]
id = "m"
[[model.route]]
provider = "a"
upstream_model = "m"
[[model.route]]
provider = "claude"
upstream_model = "m"

[[model]]
id = "solo"
[[model.route]]
provider = "a"
upstream_model = "solo"
"#;

fn r(model: &str, provider: Option<&str>) -> ModelRef {
    ModelRef { model: model.into(), provider: provider.map(str::to_string) }
}

#[test]
fn parse_splits_at_the_last_at() {
    assert_eq!(parse("m"), r("m", None));
    assert_eq!(parse("m@claude"), r("m", Some("claude")));
    assert_eq!(parse("a@b@c"), r("a@b", Some("c")));
    assert_eq!(parse("@claude"), r("", Some("claude")));
    assert_eq!(parse("m@"), r("m", Some("")));
    assert_eq!(parse("@"), r("", Some("")));
    assert_eq!(parse(""), r("", None));
    assert_eq!(parse("m@claude[1m]"), r("m", Some("claude[1m]")));
}

#[test]
fn pins_that_name_a_route_are_clean() {
    let user = r#"
[role.lead]
model = "m@claude"
[role.code]
model = "solo"
[profile.p]
overrides = { lead = "m@a", code = "m" }
[profile.p.roles.bench]
model = "solo@a"
description = "d"
prompt = "p"
"#;
    assert_eq!(errors(user), Vec::<String>::new());
}

#[test]
fn role_pin_errors() {
    let cases = [
        ("m@nope", "role.lead.model: unknown provider \"nope\" in the pin; define it as [provider.<name>]"),
        ("solo@claude", "role.lead.model: provider \"claude\" has no route for model \"solo\""),
        ("@claude", "role.lead.model: the model part of the pin must not be empty"),
        ("m@", "role.lead.model: the provider part of the pin must not be empty"),
        ("nope@zz", "role.lead.model: unknown provider \"zz\" in the pin; define it as [provider.<name>]"),
    ];
    for (value, want) in cases {
        assert_eq!(errors(&format!("[role.lead]\nmodel = \"{value}\"\n")), [want], "{value}");
    }
    // A model id that the catalog does not hold is not refused.
    for value in ["nope", "nope@claude", "m@a@claude"] {
        assert_eq!(errors(&format!("[role.lead]\nmodel = \"{value}\"\n")), Vec::<String>::new(), "{value}");
    }
}

#[test]
fn profile_pin_errors() {
    let cases = [
        ("m@nope", "unknown provider \"nope\" in the pin; define it as [provider.<name>]"),
        ("solo@claude", "provider \"claude\" has no route for model \"solo\""),
        ("@claude", "the model part of the pin must not be empty"),
        ("m@", "the provider part of the pin must not be empty"),
    ];
    for (value, want) in cases {
        let user = format!("[role.lead]\nmodel = \"m\"\n[profile.p]\noverrides = {{ lead = \"{value}\" }}\n");
        assert_eq!(errors(&user), [format!("profile.p.overrides.lead: {want}")], "{value}");
        let user = format!("[profile.p.roles.bench]\nmodel = \"{value}\"\ndescription = \"d\"\nprompt = \"p\"\n");
        assert_eq!(errors(&user), [format!("profile.p.roles.bench.model: {want}")], "{value}");
    }
}

#[test]
fn profile_validate_compares_the_model_part() {
    let c = loaded(&format!("{BASE}[role.lead]\nmodel = \"m\"\n[role.code]\nmodel = \"m\"\n")).config;
    let p = |overrides: &[(&str, &str)], bench: Option<&str>| Profile {
        name: "p".into(),
        overrides: overrides.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        roles: bench
            .map(|m| {
                BTreeMap::from([("bench".to_string(), CustomRole { model: m.into(), description: "d".into(), prompt: "p".into(), writes: false })])
            })
            .unwrap_or_default(),
        ..Default::default()
    };
    let v = |p: &Profile| validate(p, &c.role, "lead", &c.catalog.view(), Dialect::Anthropic, &BTreeSet::new()).map_err(|v| v.to_string());
    assert_eq!(v(&p(&[("code", "m@claude")], None)), Ok(()));
    assert_eq!(v(&p(&[], Some("solo@a"))), Ok(()));
    assert_eq!(v(&p(&[("code", "nope@claude")], None)), Ok(()));
    assert_eq!(v(&p(&[("code", "m@")], None)), Err("profile.p.overrides.code: the provider part of the pin must not be empty".into()));
    assert_eq!(v(&p(&[], Some("@a"))), Err("profile.p.roles.bench.model: the model part of the pin must not be empty".into()));
}
