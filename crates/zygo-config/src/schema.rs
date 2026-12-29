//! The whole config schema (§6, §7, §10, §11.1, §13, §14, §15, §16).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zygo_core::statusline::{self, Fault, Settings};
use zygo_core::{Agent, ClientSpec};

use crate::features::Features;
pub use crate::provider_kind::{Fixed, ProviderKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Invalid handoff values found in original layers before merge.
    #[serde(skip)]
    pub handoff_faults: Vec<String>,
    pub main_role: String,
    /// The `[provider.<name>]` entries (auth providers design A§5.2); a route names one.
    pub provider: BTreeMap<String, ProviderDef>,
    #[serde(rename = "model")]
    pub catalog: Catalog,
    pub role: BTreeMap<String, Role>,
    pub profile: BTreeMap<String, ProfileConfig>,
    pub user: UserConfig,
    pub server: ServerConfig,
    pub serve: ServeConfig,
    pub proxy: ProxyConfig,
    pub cache: CacheConfig,
    pub results: ResultsConfig,
    pub restore: RestoreConfig,
    pub features: Features,
    pub guards: GuardsConfig,
    pub navigation: NavigationConfig,
    pub limits: LimitsConfig,
    pub work: WorkConfig,
    pub usage: UsageConfig,
    pub statusline: StatuslineConfig,
    pub update: UpdateConfig,
    pub mail: MailConfig,
    pub workspace: WorkspaceConfig,
    pub loadout: BTreeMap<String, Loadout>,
    #[serde(rename = "marketplace")]
    pub marketplaces: Vec<Marketplace>,
    pub plugins: PluginsConfig,
    /// The `[plugin.<name>]` tables (plugin host design PH§6.4 `config`): each plugin's own table, merged key by key over
    /// the layers of §6.1. A table for a plugin that is not installed is kept.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin: BTreeMap<String, toml::Table>,
    pub redaction: RedactionConfig,
    pub learn: LearnConfig,
    pub schema_rule: Vec<SchemaRule>,
    /// `plugins_exact` at the top level, kept only so that `config check` refuses it: the key is a profile key
    /// (PH§6.9, D22). Never written back.
    #[serde(rename = "plugins_exact", skip_serializing)]
    pub misplaced_plugins_exact: Option<Removed>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            handoff_faults: Vec::new(),
            main_role: "lead".into(),
            provider: BTreeMap::new(),
            catalog: Catalog::default(),
            role: BTreeMap::new(),
            profile: BTreeMap::new(),
            user: UserConfig::default(),
            server: ServerConfig::default(),
            serve: ServeConfig::default(),
            proxy: ProxyConfig::default(),
            cache: CacheConfig::default(),
            results: ResultsConfig::default(),
            restore: RestoreConfig::default(),
            features: Features::default(),
            guards: GuardsConfig::default(),
            navigation: NavigationConfig::default(),
            limits: LimitsConfig::default(),
            work: WorkConfig::default(),
            usage: UsageConfig::default(),
            statusline: StatuslineConfig::default(),
            update: UpdateConfig::default(),
            mail: MailConfig::default(),
            workspace: WorkspaceConfig::default(),
            loadout: BTreeMap::new(),
            marketplaces: Vec::new(),
            plugins: PluginsConfig::default(),
            plugin: BTreeMap::new(),
            redaction: RedactionConfig::default(),
            learn: LearnConfig::default(),
            schema_rule: Vec::new(),
            misplaced_plugins_exact: None,
        }
    }
}

// ---- catalog (§6.3) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Catalog(pub Vec<ModelRow>);

impl Catalog {
    pub fn get(&self, id: &str) -> Option<&ModelRow> {
        self.0.iter().find(|m| m.id == id)
    }

    /// Matches `model` by catalog row `id`, falling back to the first row with a joined route
    /// whose `upstream_model` equals `model`. Empty `model` returns `None`.
    pub fn find_model(&self, model: &str) -> Option<&ModelRow> {
        if model.is_empty() {
            return None;
        }
        self.get(model).or_else(|| self.0.iter().find(|m| m.provider.iter().any(|p| p.upstream_model == model)))
    }

    /// Price table for `(model, provider)` on the row matched by [`Self::find_model`]: prefers the
    /// joined route matching `provider` when `provider` is non-empty and priced, otherwise falls
    /// back to the row's first joined route with a price.
    pub fn route_prices(&self, model: &str, provider: &str) -> Option<&Prices> {
        let row = self.find_model(model)?;
        let by_provider =
            if provider.is_empty() { None } else { row.provider.iter().find(|p| p.name == provider).and_then(|p| p.price_usd_per_mtok.as_ref()) };
        by_provider.or_else(|| row.provider.iter().find_map(|p| p.price_usd_per_mtok.as_ref()))
    }

    /// Like [`Self::route_prices`], falling back to the built-in catalog when this catalog has no
    /// priced route for `(model, provider)` (for example a stripped team-mode catalog row).
    pub fn notional_prices(&self, model: &str, provider: &str) -> Option<&Prices> {
        self.route_prices(model, provider).or_else(|| crate::builtin::catalog().route_prices(model, provider))
    }

    /// Dialects each model can be served on (§7.6 v1 pairs).
    pub fn view(&self) -> CatalogView {
        let models = self
            .0
            .iter()
            .map(|m| {
                let dialects = if m.provider.is_empty() {
                    m.dialects.iter().copied().collect()
                } else {
                    let mut d: BTreeSet<Dialect> = m.provider.iter().filter(|p| p.enabled).flat_map(|p| p.dialects.iter().copied()).collect();
                    if d.contains(&Dialect::Openai) || d.contains(&Dialect::OpenaiChat) {
                        d.insert(Dialect::Anthropic);
                    }
                    d
                };
                let view = ModelView { facts: m.facts.clone(), soft_context_window: m.soft_context_window, dialects };
                (m.id.clone(), view)
            })
            .collect();
        CatalogView { models }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelRow {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soft_context_window: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facts: Option<Facts>,
    /// The `[[model.route]]` entries in config order (A§5.2).
    pub route: Vec<Route>,
    /// The joined view: one [`Provider`] for each route whose provider entry exists, in route order, with the entry's
    /// fields and the route's `upstream_model` and price. Built by [`Config::join_routes`]; never read from or
    /// written to the config text.
    #[serde(skip)]
    pub provider: Vec<Provider>,
    /// The old form `[[model.provider]]` as the file gave it, kept only so that `config check` refuses it with the new
    /// form (A-D19). Never written back.
    #[serde(rename = "provider", skip_serializing_if = "Option::is_none")]
    pub old_provider: Option<toml::Value>,
    pub dialects: Vec<Dialect>,
    #[serde(skip)]
    pub from_team: bool,
}

/// One way to serve a model: a provider entry by name, the model id at that provider and its price (A§4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    pub provider: String,
    pub upstream_model: String,
    /// Absent on a route of a subscription provider (A-D28): its cost is 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_usd_per_mtok: Option<Prices>,
}

/// One `[provider.<name>]` entry (A§5.2). `base_url`, `dialects`, `key` and `account` are present only when the file
/// sets them, so that `config check` can refuse a field that the kind does not take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderDef {
    pub kind: ProviderKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialects: Option<Vec<Dialect>>,
    /// Absent = no key (a local endpoint, or a kind that has its own credential).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<KeyRef>,
    /// The account of a `codex` entry; absent = `default`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub enabled: bool,
    pub flags: ProviderFlags,
    /// Replaces the default outbound header list (§7.3); the never-list still applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward_headers: Option<Vec<String>>,
}

impl Default for ProviderDef {
    fn default() -> Self {
        ProviderDef {
            kind: ProviderKind::default(),
            base_url: None,
            dialects: None,
            key: None,
            account: None,
            enabled: true,
            flags: ProviderFlags::default(),
            forward_headers: None,
        }
    }
}

impl ProviderDef {
    /// The base URL: the entry's, else the kind's fixed one, else empty.
    pub fn effective_base_url(&self) -> String {
        self.base_url.clone().or_else(|| self.kind.fixed().map(|f| f.base_url.to_string())).unwrap_or_default()
    }

    /// The dialects: the entry's, else the kind's fixed ones, else none.
    pub fn effective_dialects(&self) -> Vec<Dialect> {
        self.dialects.clone().or_else(|| self.kind.fixed().map(|f| f.dialects.to_vec())).unwrap_or_default()
    }

    /// The joined [`Provider`] of `route` on this entry named `name`.
    pub fn join(&self, name: &str, route: &Route) -> Provider {
        Provider {
            name: name.to_string(),
            kind: self.kind,
            base_url: self.effective_base_url(),
            dialects: self.effective_dialects(),
            upstream_model: route.upstream_model.clone(),
            key: self.key.clone(),
            account: self.account.clone(),
            enabled: self.enabled,
            price_usd_per_mtok: route.price_usd_per_mtok.clone(),
            flags: self.flags.clone(),
            forward_headers: self.forward_headers.clone(),
        }
    }
}

impl Config {
    /// Fills each `ModelRow.provider` from its routes and `self.provider` (the joined view). A route to an unknown
    /// provider joins to nothing; `config check` refuses it.
    pub fn join_routes(&mut self) {
        for m in &mut self.catalog.0 {
            m.provider = m.route.iter().filter_map(|r| self.provider.get(&r.provider).map(|d| d.join(&r.provider, r))).collect();
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub reasoning: Reasoning,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_default_on: Option<bool>,
    pub effort_levels: Vec<Effort>,
    pub max_output_tokens: u64,
    pub context_window: u64,
    pub sampling: bool,
    pub vision: bool,
    pub structured_output: StructuredOutput,
    pub forced_tool_choice: bool,
    #[serde(deserialize_with = "date_or_string", skip_serializing_if = "Option::is_none")]
    pub verified_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// A TOML date (`2026-11-18`) or a string.
fn date_or_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    match Option::<toml::Value>::deserialize(d)? {
        None => Ok(None),
        Some(toml::Value::String(s)) => Ok(Some(s)),
        Some(toml::Value::Datetime(dt)) => Ok(Some(dt.to_string())),
        Some(v) => Err(serde::de::Error::invalid_type(serde::de::Unexpected::Other(v.type_str()), &"a date or a string")),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reasoning {
    Always,
    Switchable,
    #[default]
    None,
}

/// The §6.3 effort ladder, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StructuredOutput {
    Native,
    #[default]
    None,
}

/// The model API wire format, defined in `zygo-core` so a client descriptor can name it (K§6.1.1).
pub use zygo_core::Dialect;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    pub name: String,
    /// The kind of the provider entry (A§5.1).
    pub kind: ProviderKind,
    pub base_url: String,
    pub dialects: Vec<Dialect>,
    pub upstream_model: String,
    /// Absent = no key (a local endpoint or the passthrough host, §12.4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<KeyRef>,
    /// The account of a `codex` provider entry (A§4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_usd_per_mtok: Option<Prices>,
    pub flags: ProviderFlags,
    /// Replaces the default outbound header list (§7.3); the never-list still applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward_headers: Option<Vec<String>>,
}

impl Default for Provider {
    fn default() -> Self {
        Provider {
            name: String::new(),
            kind: ProviderKind::default(),
            base_url: String::new(),
            dialects: Vec::new(),
            upstream_model: String::new(),
            key: None,
            account: None,
            enabled: true,
            price_usd_per_mtok: None,
            flags: ProviderFlags::default(),
            forward_headers: None,
        }
    }
}

/// USD per million tokens (§6.3). `config check` refuses a rate that is negative or not finite (AU32).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prices {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// The rate of a cache write with no 5-minute rate of its own; for Anthropic, the 1-hour rate (AU33).
    pub cache_write: f64,
    /// The rate of a 5-minute cache write; absent = `cache_write` (AU33).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_5m: Option<f64>,
    /// The rates of a request whose prompt is longer than `long_context.above` (H§7.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_context: Option<LongContextPrices>,
}

/// The price tier of a long prompt: every rate of the request comes from here when
/// input + cache read + cache write tokens > `above` (H§7.3).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LongContextPrices {
    /// Prompt tokens; `config check` refuses 0 (AU32).
    pub above: u64,
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    /// Absent = this tier's `cache_write`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_5m: Option<f64>,
}

/// The token counts of one request, as `Prices::cost` reads them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Input tokens that are not a cache read or a cache write.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    /// All cache-write tokens, of every TTL.
    pub cache_write: u64,
    /// The 5-minute part of `cache_write`, when the provider reports the split (AU33).
    pub cache_write_5m: Option<u64>,
    /// The 1-hour part of `cache_write`, when the provider reports the split (AU33).
    pub cache_write_1h: Option<u64>,
}

impl Prices {
    /// The list price of one request in USD (AU5, H§7.3 step 1); `None` when the result is not finite (AU32).
    ///
    /// All rates come from `long_context` when the prompt (input + cache read + cache write) is longer than
    /// its `above`. 5-minute writes use `cache_write_5m`, else `cache_write`; 1-hour writes and writes with
    /// no TTL use `cache_write` (AU33). A split larger than `cache_write` is priced, and counted in the
    /// prompt, as reported.
    pub fn cost(&self, u: &TokenUsage) -> Option<f64> {
        let write_5m = u.cache_write_5m.unwrap_or(0);
        let write_1h = u.cache_write_1h.unwrap_or(0);
        let split = write_5m.saturating_add(write_1h);
        let written = u.cache_write.max(split);
        let prompt = u.input.saturating_add(u.cache_read).saturating_add(written);
        let (input, output, cache_read, cache_write, cache_write_5m) = match &self.long_context {
            Some(l) if prompt > l.above => (l.input, l.output, l.cache_read, l.cache_write, l.cache_write_5m),
            _ => (self.input, self.output, self.cache_read, self.cache_write, self.cache_write_5m),
        };
        let per_mtok = u.input as f64 * input
            + u.output as f64 * output
            + u.cache_read as f64 * cache_read
            + write_5m as f64 * cache_write_5m.unwrap_or(cache_write)
            + write_1h as f64 * cache_write
            + (written - split) as f64 * cache_write;
        let usd = per_mtok / 1e6;
        usd.is_finite().then_some(usd)
    }

    /// List price of a stored `requests` row (no 5m/1h cache-write TTL split): treats all
    /// `cache_write` tokens as 5-minute writes (`cache_write_5m` when defined, else `cache_write`)
    /// and applies `long_context` when `input + cache_read + cache_write > above` (D5, O§6.3).
    pub fn row_cost(&self, input: u64, output: u64, cache_read: u64, cache_write: u64) -> Option<f64> {
        self.cost(&TokenUsage { input, output, cache_read, cache_write, cache_write_5m: Some(cache_write), cache_write_1h: None })
    }
}

/// §7.5; open for later keys (unknown keys are a `config check` warning).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderFlags {
    pub zdr: bool,
    #[serde(flatten)]
    pub other: BTreeMap<String, toml::Value>,
}

/// `env:<NAME>` or `keychain:<name>` (§6.2); an empty name parses, and `check` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyRef {
    Env(String),
    Keychain(String),
}

impl KeyRef {
    pub fn name_is_empty(&self) -> bool {
        match self {
            KeyRef::Env(n) | KeyRef::Keychain(n) => n.is_empty(),
        }
    }
}

impl fmt::Display for KeyRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyRef::Env(n) => write!(f, "env:{n}"),
            KeyRef::Keychain(n) => write!(f, "keychain:{n}"),
        }
    }
}

impl FromStr for KeyRef {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let r = match s.split_once(':') {
            Some(("env", n)) => KeyRef::Env(n.into()),
            Some(("keychain", n)) => KeyRef::Keychain(n.into()),
            // The text is not echoed: a bad reference is often the key itself (C3).
            _ => return Err("expected env:<NAME> or keychain:<name>".to_string()),
        };
        Ok(r)
    }
}

impl Serialize for KeyRef {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(|_: String| serde::de::Error::invalid_value(serde::de::Unexpected::Other("another string"), &"env:<NAME> or keychain:<name>"))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CatalogView {
    pub models: BTreeMap<String, ModelView>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelView {
    pub facts: Option<Facts>,
    pub soft_context_window: Option<u64>,
    pub dialects: BTreeSet<Dialect>,
}

// ---- roles (§6.4) and profiles (§11.1) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Role {
    pub model: String,
    pub description: String,
    pub prompt: String,
    pub writes: bool,
    pub dialect_models: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<toml::Value>,
    pub overrides: BTreeMap<String, String>,
    pub disabled: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    pub plugins: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub features: Option<toml::Table>,
    pub roles: BTreeMap<String, CustomRole>,
    /// The output style of a launch with this profile (PS§6.6): a style name or `"none"`; over `[plugins]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_style: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_size: Option<toml::Value>,
    /// The Claude account of a launch with this profile (auth providers design A§5.5, A-D31): Claude Code starts with
    /// `CLAUDE_CONFIG_DIR` set to `<data_dir>/auth/claude/<name>`. No flag sets it (A-D7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_account: Option<String>,
    /// The compaction window of a launch with this profile: `<tokens>`, `<n>k`, `<n>m` or `"off"`, as `--compact`. Over
    /// `[user] compact`; under a loadout pane `compact` and the flag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
    /// The work graph program that line 2 shows in a launch with this profile (status line design SL§6.6). Over
    /// `[statusline] program` of user config and of `.zygo.toml`; under a loadout pane and the flag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// The profile's `plugins` map is the whole plugin selection of a launch with this profile (PH§6.9, D22).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plugins_exact: bool,
    /// `[profile.<name>] learn_capture` (D12): `true` or `false`. Stored as `Option<toml::Value>` so a non-boolean
    /// value loads, fails `config check`, and is skipped with a warning at launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<toml::Value>,
    /// `[profile.<name>] auto_tmux` (auto-tmux design §4.6); a non-boolean value is handled as `learn_capture`'s.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_tmux: Option<toml::Value>,
    /// `[profile.<name>.role_effort]` (D15, D17): a table mapping built-in role names to `low`, `medium`, or `high`.
    /// Stored as `Option<toml::Value>` so malformed types or values load, fail `config check`, and warn/skip at launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_effort: Option<toml::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomRole {
    pub model: String,
    pub description: String,
    pub prompt: String,
    pub writes: bool,
}

impl Default for CustomRole {
    fn default() -> Self {
        CustomRole { model: String::new(), description: String::new(), prompt: String::new(), writes: true }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_style: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_size: Option<toml::Value>,
    /// `[user.role_effort]` (D15, D17): a table mapping built-in role names to `low`, `medium`, or `high`.
    /// Stored as `Option<toml::Value>` so malformed types or values load, fail `config check`, and warn/skip at launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_effort: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_profile: Option<String>,
    /// The compaction window of every launch: `<tokens>`, `<n>k`, `<n>m` or `"off"`, as `--compact`. The lowest layer
    /// of the window (profile `compact`, loadout pane `compact`, `--compact` and `zygo compact` win).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
}

// ---- server and proxy (§7) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<KeyRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServeConfig {
    pub tokens: Vec<ServeToken>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServeToken {
    pub label: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyConfig {
    pub require_zdr: bool,
    pub strict_schemas: bool,
    pub max_inflight_mib: u64,
    pub redaction_cache_mib: u64,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        ProxyConfig { require_zdr: false, strict_schemas: false, max_inflight_mib: 512, redaction_cache_mib: 256 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheConfig {
    pub insert_markers: BTreeMap<String, bool>,
}

impl Default for CacheConfig {
    /// Each client's `insert_markers` default is its descriptor's `cache_markers`.
    fn default() -> Self {
        CacheConfig { insert_markers: Agent::ALL.iter().map(|a| (a.spec().id.to_string(), a.spec().cache_markers)).collect() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultsConfig {
    pub trim_threshold_bytes: u64,
    pub head_lines: u32,
    pub tail_lines: u32,
    /// O§9: the shaping pipeline for Bash (O§7); `false` gives the behavior at `97d8767`.
    pub shape: bool,
}

impl Default for ResultsConfig {
    fn default() -> Self {
        ResultsConfig { trim_threshold_bytes: 16384, head_lines: 60, tail_lines: 20, shape: true }
    }
}

/// The terminals `[restore] terminal` and `zygo restore --terminal` name (zygo-restore D11); `none` opens no terminal.
pub const TERMINALS: &[&str] = &["konsole", "gnome-terminal", "kitty", "wezterm", "iterm2", "none"];

/// The `[restore]` table (zygo-restore D11): set at the team, user and repository layers. No profile, loadout pane or
/// session key: restore runs outside any profile, pane or session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RestoreConfig {
    /// One of [`TERMINALS`]; `None` when no layer sets it.
    pub terminal: Option<String>,
}

// ---- guards and the repository file tables (§13.4, §13.5) ----

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Monitor,
    Notify,
    Enforce,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Monitor => "monitor",
            Level::Notify => "notify",
            Level::Enforce => "enforce",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Level {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "monitor" => Ok(Level::Monitor),
            "notify" => Ok(Level::Notify),
            "enforce" => Ok(Level::Enforce),
            _ => Err(format!("unknown level `{s}`")),
        }
    }
}

pub const GUARDS: [&str; 8] = ["claims", "scope", "navigation", "output", "trailers", "repeat", "dispositions", "verification"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuardsConfig {
    pub min_level: Level,
    pub claims: Level,
    pub scope: Level,
    pub navigation: Level,
    pub output: Level,
    pub repeat: Level,
    pub trailers: Level,
    pub dispositions: Level,
    /// VG§8.
    pub verification: Level,
}

impl Default for GuardsConfig {
    fn default() -> Self {
        GuardsConfig {
            min_level: Level::Monitor,
            claims: Level::Monitor,
            scope: Level::Monitor,
            navigation: Level::Monitor,
            output: Level::Monitor,
            repeat: Level::Monitor,
            trailers: Level::Notify,
            dispositions: Level::Enforce,
            verification: Level::Notify,
        }
    }
}

impl GuardsConfig {
    fn slot(&mut self, guard: &str) -> Option<&mut Level> {
        Some(match guard {
            "claims" => &mut self.claims,
            "scope" => &mut self.scope,
            "navigation" => &mut self.navigation,
            "output" => &mut self.output,
            "trailers" => &mut self.trailers,
            "repeat" => &mut self.repeat,
            "dispositions" => &mut self.dispositions,
            "verification" => &mut self.verification,
            _ => return None,
        })
    }

    pub fn get(&self, guard: &str) -> Option<Level> {
        Some(match guard {
            "claims" => self.claims,
            "scope" => self.scope,
            "navigation" => self.navigation,
            "output" => self.output,
            "trailers" => self.trailers,
            "repeat" => self.repeat,
            "dispositions" => self.dispositions,
            "verification" => self.verification,
            _ => return None,
        })
    }

    /// False when `guard` is not one of `GUARDS`.
    pub fn set(&mut self, guard: &str, l: Level) -> bool {
        self.slot(guard).map(|s| *s = l).is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavigationConfig {
    pub lines: u32,
}

impl Default for NavigationConfig {
    fn default() -> Self {
        NavigationConfig { lines: 400 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    /// 0 = no cap.
    pub subagent_max_turns: u32,
    /// The most agent panes a repository loadout may start, 1-32 (R§9.4); built-in, team and user layers only.
    pub max_members: u32,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        LimitsConfig { subagent_max_turns: 0, max_members: MAX_MEMBERS_DEFAULT }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkConfig {
    pub sources: Vec<String>,
}

impl Default for WorkConfig {
    fn default() -> Self {
        WorkConfig { sources: ["work-graph", "beads", "github", "branch"].map(String::from).to_vec() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageConfig {
    pub retain_days: u32,
}

impl Default for UsageConfig {
    fn default() -> Self {
        UsageConfig { retain_days: 90 }
    }
}

/// `[statusline]` (statusline HUD design §8). User config only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatuslineConfig {
    /// The removed style key (status line design SL§6.2): it loads with any string and has no effect; `config check`
    /// gives a warning when it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// `line1` (status line design SL§6.3): the layout of line 1. Any TOML value loads; `settings` checks it (SL-D6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line1: Option<toml::Value>,
    /// `drop` (status line design SL§6.3): the drop order of line 1. Any TOML value loads; `settings` checks it
    /// (SL-D6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop: Option<toml::Value>,
    /// `icons` (status line design SL§6.4, SL-D7): `auto`, `nerd` or `plain`. Any TOML value loads; `settings` checks
    /// it (SL-D6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icons: Option<toml::Value>,
    /// `line2` (status line design SL§6.5): `false` gives line 1 only. Any TOML value loads; `settings` checks it
    /// (SL-D6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line2: Option<toml::Value>,
    /// `[statusline.colors]` (status line design SL§6.4, SL-D8): a color value for each slot. Any TOML value loads;
    /// `settings` checks it slot by slot (SL-D6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<toml::Value>,
    /// `program` (status line design SL§6.6): the work graph program that line 2 shows. The lowest layer of the pick
    /// (user config); the repository file `.zygo.toml` (the one key of `[statusline]` it may set), `[profile.<name>]
    /// program`, the loadout pane, the flag and `zygo statusline program` are above it, in that order. Any TOML value
    /// loads; `program_pick` and the launcher check it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<toml::Value>,
}

impl StatuslineConfig {
    /// The repository's `program` pick: `Ok(None)` when not set, the name when valid, else the fault of the key
    /// (`program`, with a fixed reason).
    pub fn program_pick(&self) -> Result<Option<String>, Fault> {
        let Some(value) = &self.program else { return Ok(None) };
        let Some(name) = value.as_str() else { return Err(Fault { key: "program".into(), reason: statusline::EXPECTED_PROGRAM.into() }) };
        match statusline::check_program(name) {
            Ok(name) => Ok(Some(name.to_string())),
            Err(reason) => Err(Fault { key: "program".into(), reason: reason.into() }),
        }
    }

    /// The settings of the `[statusline]` keys and the faults of the keys left out, in key order (SL-D6). The one read
    /// of `[statusline]` for `config check`, the launcher, the verb and doctor. A value with no JSON form (a datetime,
    /// a non-finite float, alone or inside an array or table) is the fault `not a JSON value`; every other value is
    /// checked by `zygo_core::statusline::Settings::read`. A `colors` table is converted slot by slot (SL§6.4): a slot
    /// that is not declared is `unknown slot` before its value, a slot with no JSON form is `not a JSON value`, and the
    /// other slots stay. The faults of `colors` are in slot order, as `Settings::read` gives them.
    pub fn settings(&self) -> (Settings, Vec<Fault>) {
        let mut obj = serde_json::Map::new();
        let mut faults = Vec::new();
        let mut slot_keys: Vec<String> = Vec::new();
        let keys = [("line1", &self.line1), ("drop", &self.drop), ("icons", &self.icons), ("line2", &self.line2), ("colors", &self.colors)];
        for (key, value) in keys {
            let Some(value) = value else { continue };
            if let ("colors", toml::Value::Table(slots)) = (key, value) {
                let mut colors = serde_json::Map::new();
                for (slot, x) in slots {
                    let slot_key = format!("colors.{}", zygo_core::esc(slot));
                    slot_keys.push(slot_key.clone());
                    if statusline::slot(slot).is_none() {
                        faults.push(Fault { key: slot_key, reason: statusline::UNKNOWN_SLOT.into() });
                        continue;
                    }
                    match json_of(x) {
                        Some(j) => {
                            colors.insert(slot.clone(), j);
                        }
                        None => faults.push(Fault { key: slot_key, reason: statusline::NOT_JSON.into() }),
                    }
                }
                obj.insert(key.into(), serde_json::Value::Object(colors));
                continue;
            }
            match json_of(value) {
                Some(j) => {
                    obj.insert(key.into(), j);
                }
                None => faults.push(Fault { key: key.into(), reason: statusline::NOT_JSON.into() }),
            }
        }
        let (settings, read_faults) = Settings::read(&serde_json::Value::Object(obj));
        faults.extend(read_faults);
        let order = |f: &Fault| {
            let head = f.key.split(['[', '.']).next();
            let key = ["line1", "drop", "icons", "line2", "colors"].iter().position(|k| head == Some(*k)).unwrap_or(usize::MAX);
            (key, slot_keys.iter().position(|k| *k == f.key).unwrap_or(0))
        };
        faults.sort_by_key(order);
        (settings, faults)
    }
}

/// The JSON form of a TOML value; `None` for a datetime or a non-finite float, alone or inside an array or table.
fn json_of(v: &toml::Value) -> Option<serde_json::Value> {
    use serde_json::Value as J;
    Some(match v {
        toml::Value::String(s) => J::String(s.clone()),
        toml::Value::Integer(i) => J::from(*i),
        toml::Value::Float(f) => J::Number(serde_json::Number::from_f64(*f)?),
        toml::Value::Boolean(b) => J::Bool(*b),
        toml::Value::Datetime(_) => return None,
        toml::Value::Array(a) => J::Array(a.iter().map(json_of).collect::<Option<_>>()?),
        toml::Value::Table(t) => J::Object(t.iter().map(|(k, x)| Some((k.clone(), json_of(x)?))).collect::<Option<_>>()?),
    })
}

/// `[update]` (auto-update design, "Opt-out"). User config only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// `false` turns the update check off.
    pub check: bool,
    /// `[update.clients.<id>]`: the per-client update keys (client model design K§6.5.4 "Flag").
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub clients: BTreeMap<String, UpdateClient>,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        UpdateConfig { check: true, clients: BTreeMap::new() }
    }
}

/// `[update.clients.<id>]` (K§6.5.4 "Flag"). `announce` turns zygo's notice of the client's new releases on or off;
/// unset, the default is NOT the client's `announces_own_updates` fact ([`announce_client_updates`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateClient {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
}

/// The flag `[update.clients.<id>] announce` of the client `spec` (K§6.5.4 "Flag"): the user key, else NOT the
/// client's `announces_own_updates` fact. Only user config sets the key (`[update]` is user-only).
pub fn announce_client_updates(cfg: &Config, spec: &ClientSpec) -> bool {
    cfg.update.clients.get(spec.id).and_then(|c| c.announce).unwrap_or(!spec.announces_own_updates)
}

/// `[mail.workspace.<name>]` (mail sync design S§11): the per-workspace mail sync keys. `sync` turns sync on for that
/// workspace; `remote` defaults to `origin`; `host` overrides `[mail] host`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailSyncWorkspace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

/// `[mail]` (workspace mail design M§11). User config only; `keep` and `wake_gap` in the form [`parse_duration`] reads.
/// `host`, `sync_gap` and `workspace` are mail sync design S§11; `sync_gap` takes `<n>s`, `<n>m` or `<n>h`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MailConfig {
    pub keep: String,
    pub max_unread: u32,
    pub wake_gap: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub sync_gap: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub workspace: BTreeMap<String, MailSyncWorkspace>,
}

impl Default for MailConfig {
    fn default() -> Self {
        MailConfig { keep: "30d".into(), max_unread: 500, wake_gap: "30s".into(), host: None, sync_gap: "60s".into(), workspace: BTreeMap::new() }
    }
}

/// A duration written as `<n>s`, `<n>m`, `<n>h` or `<n>d` (W§11 drain_timeout, M§11 keep and wake_gap; W§19): ASCII digits and
/// one unit letter. `None` for any other text and for a value that does not fit in `u64` seconds.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let (unit, digits) = s.as_bytes().split_last()?;
    let scale: u64 = match unit {
        b's' => 1,
        b'm' => 60,
        b'h' => 3600,
        b'd' => 86400,
        _ => return None,
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n: u64 = std::str::from_utf8(digits).ok()?.parse().ok()?;
    n.checked_mul(scale).map(Duration::from_secs)
}

/// The mail host form (mail sync design S§5, S§11): `^[a-z0-9][a-z0-9-]{0,31}$`.
pub fn valid_mail_host(s: &str) -> bool {
    let b = s.as_bytes();
    let lower_digit = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    matches!(b.first(), Some(c) if lower_digit(c)) && b.len() <= 32 && b[1..].iter().all(|c| lower_digit(c) || *c == b'-')
}

/// The mail sync branch form (mail sync design S§11): `^zygo/[a-z0-9][a-z0-9-]{0,31}$`.
pub fn valid_sync_branch(s: &str) -> bool {
    s.strip_prefix("zygo/").is_some_and(valid_mail_host)
}

/// `[mail] sync_gap` (mail sync design S§11, S§8.4): [`parse_duration`] without the `d` unit.
pub(crate) fn parse_sync_gap(s: &str) -> Option<Duration> {
    if s.ends_with('d') {
        return None;
    }
    parse_duration(s)
}

/// The loadout that needs no config (workspaces design W§11, AU45): one pane of the default client (`Agent::DEFAULT`)
/// in the main worktree.
pub const BUILTIN_LOADOUT: &str = "solo";

/// The name of the loadout that the workspace definition gives (R§9.1). `config check` decides
/// `default_loadout = "repository"` by this name (R§10, FX-29) and does not depend on the definition read.
pub const REPOSITORY_LOADOUT: &str = "repository";

/// The values of `loadout.<name>.window.pane.kind` (W§11) and of `panes[].kind` (W§7.2): the id of each client of
/// `Agent::ALL`, in that order, then `shell`; `config check` refuses any other value.
pub const LOADOUT_KINDS: [&str; Agent::COUNT + 1] = {
    let mut kinds = ["shell"; Agent::COUNT + 1];
    let mut i = 0;
    while i < Agent::COUNT {
        kinds[i] = Agent::ALL[i].spec().id;
        i += 1;
    }
    kinds
};

/// Joins `items` as the config texts do: `""` for none, the item for one, else `a, b or c`.
pub fn or_list<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [head @ .., last] => {
            let head: Vec<&str> = head.iter().map(AsRef::as_ref).collect();
            format!("{} or {}", head.join(", "), last.as_ref())
        }
    }
}

/// The id of each client of `Agent::ALL` whose descriptor passes `f`, in that order (K§6.1.2 concern 8).
pub fn kinds_where(f: fn(&ClientSpec) -> bool) -> Vec<&'static str> {
    Agent::ALL.iter().map(|a| a.spec()).filter(|s| f(s)).map(|s| s.id).collect()
}

/// A pane of the client may set `config_dir`: zygo saves the client's config folder (AU61, concern 8).
pub fn takes_config_dir(spec: &ClientSpec) -> bool {
    spec.config_dir_env.is_some()
}

/// A pane of the client may set `pool`: a pool member gets a config folder and its roles run on the client's Claude
/// login (R§9.5, auth providers design A§5.8): the client sends a Claude credential and zygo saves its config folder.
pub fn takes_pool(spec: &ClientSpec) -> bool {
    spec.passthrough_credential.is_some() && takes_config_dir(spec)
}

/// The values of `loadout.<name>.window.pane.job` (workspace definition design R§9.3); `config check` refuses any other
/// value.
pub const JOBS: [&str; 2] = ["orchestrator", "worker"];

/// `[limits] max_members` when no layer sets it (R§9.4).
pub const MAX_MEMBERS_DEFAULT: u32 = 8;

/// `[workspace]` (workspaces design W§11, AU10). User config only, but `auto_tmux`, which team config and
/// `.zygo.toml` may set too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    /// The loadout of `zygo up` with no name: [`BUILTIN_LOADOUT`] or a key of `[loadout]`.
    pub default_loadout: String,
    /// A draining workspace refuses new dispatches (OP6).
    pub drain_block_dispatch: bool,
    /// How long a drain waits (AU4), in the form [`parse_duration`] reads.
    pub drain_timeout: String,
    /// The config-directory pool (R§9.5); `~` expanded as `--config-dir` does; absolute after that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// Auto-tmux design §4.6, D5: `true` (the default) or `false`; read with `resolve_auto_tmux`. Stored as
    /// `Option<toml::Value>` so a non-boolean value loads, fails `config check`, and is skipped with a warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_tmux: Option<toml::Value>,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        WorkspaceConfig {
            default_loadout: BUILTIN_LOADOUT.into(),
            drain_block_dispatch: true,
            drain_timeout: "10m".into(),
            pool: None,
            auto_tmux: None,
        }
    }
}

/// `[loadout.<name>]` (workspaces design W§11, AU10): the windows that `zygo up` starts. User config only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loadout {
    /// Workspace slice design WS§6.3: the systemd slice unit of the tmux server of a workspace of this loadout;
    /// checked by `check::valid_slice`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slice: Option<String>,
    pub window: Vec<LoadoutWindow>,
}

/// `[[loadout.<name>.window]]` (W§11). User config only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutWindow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    pub pane: Vec<LoadoutPane>,
}

/// `[[loadout.<name>.window.pane]]` (W§11). User config only. An unset field takes the default of `zygo claude` or
/// `zygo opencode` (AU45).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoadoutPane {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_style: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_size: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport: Option<toml::Value>,
    /// One of [`LOADOUT_KINDS`]; `config check` refuses any other value.
    pub kind: String,
    /// The member name (M§6); config check applies zygo_core::ids::valid_member_name and uniqueness in the loadout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// One of [`JOBS`] (R§9.3); absent: no job.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub args: Vec<String>,
    pub yolo: bool,
    /// The removed key `passthrough` as the file gave it, kept only so that `config check` refuses it with the pin
    /// form (auth providers design A§5.8, D5). Never written back.
    #[serde(rename = "passthrough", skip_serializing)]
    pub old_passthrough: Option<Removed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact: Option<String>,
    /// The work graph program that line 2 of the status line shows (status line design SL§6.6), as the flag
    /// `--statusline-program`. Over `[statusline] program` of user config and of `.zygo.toml` and over
    /// `[profile.<name>] program`; under the flag and `zygo statusline program`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statusline_program: Option<String>,
    /// Only with a kind that [`takes_config_dir`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    /// The config directory from `[workspace] pool` (R§9.5). Only with a kind that [`takes_pool`]; not with `config_dir`.
    pub pool: bool,
    /// Absolute, relative to the main worktree, or `branch:<name>` for the worktree that has that branch checked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// `[[loadout.<name>.window.pane]] learn_capture` (D12): `true` or `false`. Stored as `Option<toml::Value>` so a
    /// non-boolean value loads, fails `config check`, and is skipped with a warning at launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<toml::Value>,
    /// `[[loadout.<name>.window.pane]] role_effort` (D15, D17): a table mapping built-in role names to `low`, `medium`,
    /// or `high`. Stored as `Option<toml::Value>` so malformed types or values load, fail `config check`, and warn/skip
    /// at launch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_effort: Option<toml::Value>,
}

/// A removed or misplaced key that the file holds (any value): read only so that `config check` can refuse it by name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Removed;

impl<'de> Deserialize<'de> for Removed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(d).map(|_| Removed)
    }
}

// ---- plugins (§15) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Marketplace {
    pub name: String,
    pub source: String,
    #[serde(rename = "ref")]
    pub git_ref: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    pub default_on: Vec<String>,
    pub required: Vec<String>,
    pub approvals: Vec<Approval>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Approval {
    pub plugin: String,
    pub digest: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginsConfig {
    pub enable: Vec<String>,
    pub disable: Vec<String>,
    /// The output style of each launch with no profile key (plugin sources design PS§6.6): a style name
    /// (`zygo_config::style_name`) or `"none"`. No key in any layer: the default style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_style: Option<toml::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_size: Option<toml::Value>,
    /// `[plugins] plugins_exact`, kept only so that `config check` refuses it: the key is a profile key (PH§6.9, D22).
    /// Never written back.
    #[serde(rename = "plugins_exact", skip_serializing)]
    pub misplaced_plugins_exact: Option<Removed>,
}

// ---- redaction (§16) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RedactionConfig {
    pub pattern: Vec<RedactionPattern>,
    pub content: ContentConfig,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RedactionPattern {
    pub id: String,
    pub pattern: String,
    pub action: Action,
    pub description: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    #[default]
    Redact,
    Block,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentConfig {
    pub replacement: String,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

impl Default for ContentConfig {
    fn default() -> Self {
        ContentConfig { replacement: "🤬".into(), allow: Vec::new(), deny: Vec::new() }
    }
}

// ---- learn (§4.4, D5, D12) ----

/// `[learn]` (D5, D12): opt-in live session friction capture.
///
/// `capture` is stored as `Option<toml::Value>` so non-boolean values load, fail `zygo config check`, and are skipped
/// with a warning at launch to the next lower layer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LearnConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<toml::Value>,
}

// ---- strict-schema rules (§7.6) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SchemaRule {
    pub family: Family,
    pub code: String,
    pub severity: RuleSeverity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    #[default]
    Anthropic,
    Openai,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Anthropic => "anthropic",
            Family::Openai => "openai",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleSeverity {
    #[default]
    Refuse,
    Warn,
}
