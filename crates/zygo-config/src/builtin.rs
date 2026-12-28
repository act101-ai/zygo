//! Layer 1 of §6.1: catalog, roles, prompts, redaction patterns, schema rules, agent minimums.
use std::collections::BTreeMap;
use std::sync::OnceLock;

use semver::Version;
use serde::Deserialize;
use zygo_core::Agent;

use crate::builtin_patterns::builtin_patterns;
use crate::schema::{Catalog, Config, Marketplace, ModelRow, ProviderDef, Role, SchemaRule};

#[derive(Deserialize)]
struct CatalogFile {
    provider: BTreeMap<String, ProviderDef>,
    model: Vec<ModelRow>,
}
#[derive(Deserialize)]
struct RolesFile {
    main_role: String,
    role: BTreeMap<String, Role>,
}
#[derive(Deserialize)]
struct RulesFile {
    schema_rule: Vec<SchemaRule>,
}
#[derive(Deserialize)]
struct MarketplaceFile {
    marketplace: Vec<Marketplace>,
}

/// The built-in layer as a `Config`: `Config::default()` with the provider entries and the catalog (routes joined), `main_role`, roles, the built-in marketplace (§15.9), `redaction.pattern = builtin_patterns()` and `schema_rule = schema_rules()` from the data files.
pub fn defaults() -> Config {
    let catalog: CatalogFile = toml::from_str(include_str!("../data/catalog.toml")).expect("built-in catalog is valid TOML");
    let roles: RolesFile = toml::from_str(include_str!("../data/roles.toml")).expect("built-in roles are valid TOML");
    let market: MarketplaceFile = toml::from_str(include_str!("../data/marketplace.toml")).expect("built-in marketplace is valid TOML");
    let mut c = Config {
        provider: catalog.provider,
        catalog: Catalog(catalog.model),
        main_role: roles.main_role,
        role: roles.role,
        marketplaces: market.marketplace,
        schema_rule: schema_rules(),
        ..Config::default()
    };
    c.redaction.pattern = builtin_patterns();
    // MK§6.5, D40, the rule of 2026-12-27: `git_ref` is the tag `v<version>` of this release and `commit` is the commit of
    // the compiled-in pin file. The sync takes exactly that pin, never a later tag: D12 does not apply to the built-in
    // tree (it applies to its external plugins). The pin file also anchors first-party host-rights digests (D40).
    for m in &mut c.marketplaces {
        m.git_ref = format!("v{}", env!("CARGO_PKG_VERSION"));
        m.commit = crate::marketplace_pin::builtin().map(|p| p.commit.clone());
    }
    c.join_routes();
    c
}

/// The built-in catalog (`defaults().catalog`, routes joined), initialized once on first use.
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| defaults().catalog)
}

/// The built-in `[[schema_rule]]` set in its fixed order, parsed from `data/schema_rules.toml`.
pub fn schema_rules() -> Vec<SchemaRule> {
    let f: RulesFile = toml::from_str(include_str!("../data/schema_rules.toml")).expect("built-in schema rules are valid TOML");
    f.schema_rule
}

/// The minimum supported version of `agent` from its descriptor (`Agent::spec().min_version`), parsed with `Version::parse`.
pub fn min_agent_version(agent: Agent) -> Version {
    Version::parse(agent.spec().min_version).expect("minimum version is semver")
}

/// The first unsupported version of `spec` (`ClientSpec::max_version`, an exclusive upper bound), parsed with
/// `Version::parse`; `None` when the client has no upper bound.
pub fn max_client_version(spec: &zygo_core::ClientSpec) -> Option<Version> {
    spec.max_version.map(|v| Version::parse(v).expect("maximum version is semver"))
}

/// Whether `v` is at or past the first unsupported version of `spec`. The prerelease of `v` is ignored, so a
/// prerelease of the first unsupported version (such as 2.0.0-beta) is also past it.
pub fn past_max_version(spec: &zygo_core::ClientSpec, v: &Version) -> bool {
    max_client_version(spec).is_some_and(|m| Version::new(v.major, v.minor, v.patch) >= m)
}

/// Whether `v` is below the first supported version of `spec` (`ClientSpec::refuse_below`, OpenCode 2 design V§6.5).
/// Plain semver order: a prerelease of it (such as 2.0.0-beta) is below it, as a prerelease of a minimum is
/// (`docs/premises.md`).
pub fn below_refusal(spec: &zygo_core::ClientSpec, v: &Version) -> bool {
    spec.refuse_below.is_some_and(|b| *v < Version::parse(b).expect("refuse_below is semver"))
}
