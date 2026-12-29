//! Session state (§7.2): creation, token, liveness, overrides (§10.2.4, §17.1). No session expires by idle time:
//! a session ends when its launcher deletes it or its proxy stops.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use zygo_config::keys::Secret;
use zygo_config::profile::{validate, Profile};
use zygo_config::{CustomRole, Features, GuardsConfig, KeyRef, Merged, Provider, ProviderKind, Role, TokenUsage};
use zygo_core::ids::ulid;
use zygo_core::Agent;
use zygo_redact::act_lite_store::{StoredValue, MIN_VALUE_BYTES};
use zygo_redact::cache::SESSION_CAP_BYTES;
use zygo_redact::{compile, compile_with_store, CachePool, Compiled, SessionCache};

use crate::client::SessionStatus;
use crate::errors::ZygoError;
use crate::kind;
use crate::kind::codex::CodexQuota;
use crate::kind::LoginDirs;
use crate::plugin_stage::SessionStages;
use crate::provider::{allowed, KeyResolver};
use crate::resolve;
use crate::window::{self, RequestWindows};

pub const SUSPEND_AFTER: Duration = Duration::from_secs(5 * 60); // §7.2
pub const WINDOW_MIN: u64 = 100_000; // §10.2.4
pub const WINDOW_MAX: u64 = 10_000_000; // §10.2.4
pub const REDACTION_NOTE: &str = "act-lite store values not used for redaction: their pattern does not build";

/// The longest stored model name in bytes (author's call, HUD-5 review): a model name is client text.
/// Public for the HUD, which compares the stdin model with the served name in these terms (H§6.1 AU10).
pub const MODEL_NAME_MAX: usize = 128;

/// The last main-loop request (AU29): its model (`None` for an empty name) and, when the serving config had the
/// served row, that row's windows.
struct MainLoop {
    model: Option<String>,
    windows: Option<RequestWindows>,
}

/// Team-token check for serve mode (§7.2); N16 supplies the real one.
pub trait TeamAuth: Send + Sync {
    fn label_for(&self, token: &str) -> Option<String>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn utc(&self) -> OffsetDateTime;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn utc(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Test clock: both readings are the start plus the advanced offset.
#[doc(hidden)]
pub struct ManualClock {
    start: Instant,
    start_utc: OffsetDateTime,
    offset: Mutex<Duration>,
}

impl ManualClock {
    pub fn new() -> Arc<ManualClock> {
        Arc::new(ManualClock { start: Instant::now(), start_utc: OffsetDateTime::now_utc(), offset: Mutex::new(Duration::ZERO) })
    }
    pub fn advance(&self, d: Duration) {
        *lock(&self.offset) += d;
    }
    fn offset(&self) -> Duration {
        *lock(&self.offset)
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.start + self.offset()
    }
    fn utc(&self) -> OffsetDateTime {
        self.start_utc + self.offset()
    }
}

/// A poisoned lock still holds consistent state here (every critical section is a plain field update).
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// JSON: a number, or the string "off".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowArg {
    Tokens(u64),
    Off,
}

/// The `--compact` value: `<n>`, `<n>k` or `<n>m` within `WINDOW_MIN..=WINDOW_MAX`, or `off`. `None` for any other text
/// (`on` included). One parser for the flag, the loadout pane key and the `[user]` and `[profile.<name>]` key `compact`.
pub fn parse_window_arg(s: &str) -> Option<WindowArg> {
    if s == "off" {
        return Some(WindowArg::Off);
    }
    let (digits, unit) = match (s.strip_suffix('k'), s.strip_suffix('m')) {
        (Some(d), _) => (d, 1_000),
        (_, Some(d)) => (d, 1_000_000),
        _ => (s, 1),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = digits.parse::<u64>().ok()?.checked_mul(unit)?;
    (WINDOW_MIN..=WINDOW_MAX).contains(&n).then_some(WindowArg::Tokens(n))
}

impl Serialize for WindowArg {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            WindowArg::Tokens(n) => s.serialize_u64(*n),
            WindowArg::Off => s.serialize_str("off"),
        }
    }
}

impl<'de> Deserialize<'de> for WindowArg {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Tokens(u64),
            Word(String),
        }
        match Wire::deserialize(d)? {
            Wire::Tokens(n) => Ok(WindowArg::Tokens(n)),
            Wire::Word(w) if w == "off" => Ok(WindowArg::Off),
            Wire::Word(_) => Err(serde::de::Error::custom("window must be a number or \"off\"")),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction_content: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<bool>,
}

/// How the client was launched (auth providers design A§4, A§5.4): `login` keeps the client's own login (a Claude
/// login, identified by `X-Zygo-Token`); `key` uses the session token as the client's key. Config text `login`, `key`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    Login,
    #[default]
    Key,
}

/// Over HTTP an unknown field is refused (§7.3 note); the skipped fields count as unknown there.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRequest {
    pub agent: Agent,
    pub agent_version: String,
    pub profile: Option<Profile>,
    pub mode: LaunchMode,
    pub repo: Option<String>,
    pub work: Option<String>,
    /// Pane-level `[[loadout.<name>.window.pane]] learn_capture` (local/direct launch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane_learn_capture: Option<bool>,
    /// Launch `--learn-capture <on|off>` CLI flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learn_capture: Option<bool>,
    /// §16.1 A1: local mode only, in-process, never logged.
    #[serde(skip)]
    pub stored_values: Vec<StoredValue>,
    /// `<marketplace>:<plugin>` names the serving config knows (profile validation, §11.3).
    /// HTTP creation replaces it with the server's own set (`StartOpts::known_plugins`).
    #[serde(skip)]
    pub known_plugins: BTreeSet<String>,
    /// The id of the session's plugin set (PH§6.8), written on each request row; `None`: no set, a null column. Local
    /// mode only: over HTTP the field is refused, and a server session has the set of the team's plugins (PH§6.12).
    #[serde(skip)]
    pub plugin_set: Option<String>,
}

/// §7.2 "the session's view with the profile applied".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionConfig {
    pub main_role: String,
    /// Bundle roles minus `disabled`; `model` = the profile override when set.
    pub roles: BTreeMap<String, Role>,
    pub custom_roles: BTreeMap<String, CustomRole>,
    /// Catalog ids served on the agent's dialect.
    pub models: Vec<String>,
    pub guards: GuardsConfig,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SessionGrant {
    pub session: String,
    pub token: String,
    pub config: SessionConfig,
    /// Always empty: no session expires by idle time (§7.2, FIX-18). Kept on the wire because a client that requires
    /// the field parses this reply; read as empty when absent.
    #[serde(default)]
    pub expires_at: String,
    pub profile_warning: Option<String>,
    pub redaction_note: Option<String>,
    /// `USAGE_OFF_NOTE` when the usage database did not open.
    #[serde(default)]
    pub usage_note: Option<String>,
}

impl fmt::Debug for SessionGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionGrant")
            .field("session", &self.session)
            .field("token", &"[redacted]")
            .field("config", &self.config)
            .field("expires_at", &self.expires_at)
            .field("profile_warning", &self.profile_warning)
            .field("redaction_note", &self.redaction_note)
            .field("usage_note", &self.usage_note)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PromptUsage {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// The session's running sums for the status reply (AU5, AU15, AU16).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Spend {
    tokens_in: u64,
    tokens_out: u64,
    usd: f64,
    requests_total: u64,
    requests_priced: u64,
}

pub struct Redaction {
    pub compiled: Compiled,
    pub secret_cache: Mutex<SessionCache>,
    pub content_cache: Mutex<SessionCache>,
}

struct Live {
    last_heartbeat: Instant,
    compact: Option<WindowArg>,
    settings: SessionSettings,
    usage: PromptUsage,
    spend: Spend,
    used_context: Option<u64>,
    main_loop: Option<MainLoop>,
    requests_in_flight: u64,
    last_request_end: Option<OffsetDateTime>,
    /// The Codex seven-day window of the last served response that had it (quota HUD design Q§5.3).
    codex_quota: Option<CodexQuota>,
    /// Per-session `learn.capture` override (`None` falls back to launch/config layers).
    learn_capture_override: Option<bool>,
    /// Explicit active loop/guard episode marker for `content_redaction` events.
    active_episode: bool,
    /// Authenticated `GET /genai/v1beta/models` requests whose `User-Agent` contained `auth_method=gateway` (AP§8.3 step 3).
    genai_model_reads: u64,
    /// Conversation IDs admitted on the genai routes for this session (AP§9.3).
    admitted_conversations: HashSet<String>,
    handoff_conversation: Option<String>,
    handoff_generation: u64,
    handoff_turns: u64,
}

pub struct SessionState {
    pub id: String,
    pub agent: Agent,
    pub agent_version: String,
    pub profile: Option<Profile>,
    pub mode: LaunchMode,
    pub repo: Option<String>,
    /// The work item at launch. It is fixed: the usage rows and the `X-Zygo-Work` header keep it, and `zygo status`
    /// prints the item of the checkout now when one resolves (D6).
    pub work: Option<String>,
    pub team_label: Option<String>,
    /// The serving config snapshot at creation.
    pub cfg: Arc<Merged>,
    pub config: SessionConfig,
    pub redaction: Redaction,
    /// Model id → provider name (§10.4).
    pub pins: Mutex<BTreeMap<String, String>>,
    token_sha256: [u8; 32],
    profile_features: Features,
    usage_note: Option<String>,
    learn_dir: Option<PathBuf>,
    pane_learn_capture: Option<bool>,
    launch_learn_capture: Option<bool>,
    live: Mutex<Live>,
    plugins: Mutex<Plugins>,
    clock: Arc<dyn Clock>,
    /// The last key store read of each `keychain:` reference, as text, for the status path.
    key_cache: Mutex<HashMap<String, (Instant, Option<Secret>)>>,
    /// Local mode only: `(resume_transport_dir, native_history_store)` for genai admission checks (AP§9.3).
    genai_admission: Mutex<Option<(PathBuf, String)>>,
}

/// The shortest time between two key store reads of one key reference on the status path (D10).
pub const KEY_READ_EVERY: Duration = Duration::from_secs(60);

/// The status path's view of the provider keys: a `keychain:` reference reads `inner` at most once in
/// `KEY_READ_EVERY`; an `env:` reference reads `inner` each time.
struct CachedKeys<'a> {
    inner: &'a dyn KeyResolver,
    cache: &'a Mutex<HashMap<String, (Instant, Option<Secret>)>>,
    now: Instant,
}

impl KeyResolver for CachedKeys<'_> {
    fn resolve(&self, r: &KeyRef) -> Option<Secret> {
        if !matches!(r, KeyRef::Keychain(_)) {
            return self.inner.resolve(r);
        }
        let mut c = lock(self.cache);
        let id = r.to_string();
        if let Some((at, v)) = c.get(&id) {
            if self.now.saturating_duration_since(*at) < KEY_READ_EVERY {
                return v.clone();
            }
        }
        let v = self.inner.resolve(r);
        c.insert(id, (self.now, v.clone()));
        v
    }
    fn logins(&self) -> LoginDirs {
        self.inner.logins()
    }
}

/// The session's plugin set id and the instances of its proxy stages (PH§6.2, PH§6.8).
#[derive(Default)]
struct Plugins {
    set_id: Option<String>,
    stages: Option<Arc<SessionStages>>,
}

fn rfc3339(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).expect("a UTC time formats as RFC 3339")
}

impl SessionState {
    pub(crate) fn start_conversation(&self, id: &str) {
        let mut live = lock(&self.live);
        if live.handoff_conversation.as_deref() != Some(id) {
            live.handoff_conversation = Some(id.to_owned());
            live.handoff_generation = live.handoff_generation.wrapping_add(1);
            live.handoff_turns = 0;
        }
    }

    pub(crate) fn handoff_generation(&self) -> u64 {
        lock(&self.live).handoff_generation
    }

    pub(crate) fn handoff_turns(&self) -> u64 {
        lock(&self.live).handoff_turns
    }

    pub(crate) fn complete_handoff_turn(&self, generation: u64) {
        let mut live = lock(&self.live);
        if live.handoff_generation == generation {
            live.handoff_turns = live.handoff_turns.saturating_add(1);
        }
    }

    /// The id of the session's plugin set: the column `plugin_set` of each request row (PH§6.8).
    pub fn plugin_set(&self) -> Option<String> {
        lock(&self.plugins).set_id.clone()
    }

    /// The proxy stages of the session's plugins, if it has any.
    pub(crate) fn stages(&self) -> Option<Arc<SessionStages>> {
        lock(&self.plugins).stages.clone()
    }

    /// Sets the session's plugin set: its id and its stages. A request already in the pipeline keeps what it read.
    pub(crate) fn set_plugins(&self, set_id: Option<String>, stages: Option<Arc<SessionStages>>) {
        *lock(&self.plugins) = Plugins { set_id, stages };
    }

    /// The profile's features, then the session's `redaction_content` setting.
    pub fn features(&self) -> Features {
        let mut f = self.profile_features.clone();
        if let Some(c) = lock(&self.live).settings.redaction_content {
            f.redaction.content = c;
        }
        f
    }
    pub fn compact(&self) -> Option<WindowArg> {
        lock(&self.live).compact
    }
    pub fn settings(&self) -> SessionSettings {
        lock(&self.live).settings.clone()
    }

    /// Effective `[learn] capture` resolved across team, user, repository, profile, pane, launch flag, and session override layers (D12).
    pub fn learn_capture(&self) -> bool {
        let ov = zygo_core::overrides::Overrides { learn_capture: lock(&self.live).learn_capture_override, ..Default::default() };
        zygo_config::resolve_learn_capture(
            &self.cfg,
            self.profile.as_ref().map(|p| p.name.as_str()),
            self.pane_learn_capture,
            self.launch_learn_capture,
            &ov,
        )
    }

    /// Sets or clears the session-level `learn.capture` override (`None` clears it); team lock still keeps capture off.
    pub fn set_learn_capture(&self, capture: Option<bool>) {
        let mut l = lock(&self.live);
        l.learn_capture_override = capture;
        l.settings.learn_capture = capture;
    }

    /// Marks whether an active loop or guard episode exists in this session.
    pub fn set_active_episode(&self, active: bool) {
        lock(&self.live).active_episode = active;
    }

    pub fn active_episode(&self) -> bool {
        lock(&self.live).active_episode
    }

    pub fn learn_dir(&self) -> Option<&Path> {
        self.learn_dir.as_deref()
    }

    pub(crate) fn learn_store(&self) -> Option<zygo_redact::learn::LearnStore> {
        self.learn_dir.as_ref().map(zygo_redact::learn::LearnStore::new)
    }

    pub(crate) fn utc_timestamp(&self) -> i64 {
        self.clock.utc().unix_timestamp()
    }
    /// Sums for the cache share (§10.7).
    pub fn add_usage(&self, u: PromptUsage) {
        Self::add_prompt(&mut lock(&self.live), u);
    }
    fn add_prompt(l: &mut Live, u: PromptUsage) {
        l.usage.input = l.usage.input.saturating_add(u.input);
        l.usage.cache_read = l.usage.cache_read.saturating_add(u.cache_read);
        l.usage.cache_write = l.usage.cache_write.saturating_add(u.cache_write);
    }
    /// One request's tokens and its `Prices::cost` result (`None`: not priced), under one lock (H§7.3 step 3): the
    /// `add_usage` sums, tokens in (input + cache read + cache write) and out (AU16), and, for a request with at
    /// least one token, the counts and the spend (AU15). The split parts of `u` are not read: `cache_write` is the
    /// total. For a team session the caller gives the cost at the built-in list prices, never at a configured
    /// price: `status` sends the sum (AU14).
    pub fn add_request(&self, u: &TokenUsage, cost: Option<f64>) {
        let prompt = u.input.saturating_add(u.cache_read).saturating_add(u.cache_write);
        let mut l = lock(&self.live);
        Self::add_prompt(&mut l, PromptUsage { input: u.input, cache_read: u.cache_read, cache_write: u.cache_write });
        let s = &mut l.spend;
        s.tokens_in = s.tokens_in.saturating_add(prompt);
        s.tokens_out = s.tokens_out.saturating_add(u.output);
        if prompt == 0 && u.output == 0 {
            return;
        }
        s.requests_total += 1;
        if let Some(c) = cost {
            s.requests_priced += 1;
            s.usd += c;
        }
    }
    pub fn set_used_context(&self, prompt: u64) {
        lock(&self.live).used_context = Some(prompt);
    }
    /// The last main-loop request (AU29), under one lock; the name is cut to `MODEL_NAME_MAX` bytes.
    pub(crate) fn set_main_loop(&self, prompt: u64, model: &str, windows: Option<RequestWindows>) {
        let model = (!model.is_empty()).then(|| model[..model.floor_char_boundary(MODEL_NAME_MAX)].to_string());
        let mut l = lock(&self.live);
        l.used_context = Some(prompt);
        l.main_loop = Some(MainLoop { model, windows });
    }
    /// The first usable candidate of the main role, as stages 2 and 5 take it at this time (A§5.8, A-D30): the
    /// candidates of `resolve` on the serving config `cfg` (a pin gives its route only; else config order with the
    /// cache pin first), then the stage 5 checks without a request. A `claude` candidate is usable only in login mode,
    /// where the client sends its Claude login; another kind is usable when `kind::usable` holds. `None` when the
    /// main role does not resolve or no candidate is usable.
    pub fn main_provider(&self, cfg: &Merged, keys: &dyn KeyResolver) -> Option<Provider> {
        let r = resolve::resolve(&self.config.main_role, self.agent.spec().dialect?, self, cfg).ok()?;
        let require_zdr = cfg.config.proxy.require_zdr;
        r.candidates.into_iter().find(|p| match p.kind {
            ProviderKind::Claude => p.enabled && !(require_zdr && !p.flags.zdr) && allowed(&p.base_url, &[]) && self.mode == LaunchMode::Login,
            _ => kind::usable(p, keys, self.agent, require_zdr),
        })
    }

    /// The status reply (§17.1, H§7.2): `status` with `main_provider` and `main_provider_kind` (A§5.8); `cfg` is the
    /// serving config and `keys` the provider keys of stage 5. A `keychain:` key is read from `keys` at most once in
    /// `KEY_READ_EVERY` per key reference; between reads the last result stands (D10).
    pub fn reply(&self, cfg: &Merged, keys: &dyn KeyResolver) -> SessionStatus {
        let cached = CachedKeys { inner: keys, cache: &self.key_cache, now: self.clock.now() };
        let main = self.main_provider(cfg, &cached);
        SessionStatus { main_provider_kind: main.as_ref().map(|p| p.kind), main_provider: main.map(|p| p.name), ..self.status() }
    }

    /// The session's own status data, without the provider fields, which need the serving config and the keys
    /// (`reply`).
    pub fn status(&self) -> SessionStatus {
        let l = lock(&self.live);
        let (model, w) = match &l.main_loop {
            Some(m) => (m.model.clone(), m.windows.clone()),
            None if self.mode == LaunchMode::Login => (None, None),
            None => {
                let r = self.config.roles.get(&self.config.main_role);
                // A pinned role `m@p` names the model `m`; the catalog key and the shown name drop the pin.
                let name = r.map(|r| zygo_config::pin::parse(&r.model).model);
                let row = name.as_ref().and_then(|n| self.cfg.config.catalog.get(n));
                (name, row.map(|row| RequestWindows::of(row, window::agent_window(row))))
            }
        };
        let context_window = w.as_ref().and_then(|w| w.context_window);
        let (threshold, effective_window) = w.map_or((None, None), |w| {
            let row = w.view();
            let s = context_window.and_then(|cw| window::safety(cw, w.agent_window));
            (window::soft_threshold(l.compact, &row, s), window::effective_for(l.compact, &row, w.agent_window))
        });
        let u = l.usage;
        let total = u.input as f64 + u.cache_read as f64 + u.cache_write as f64;
        // A team session's sum is at the built-in list prices (`Pending::drop`), so it is sent, marked notional:
        // no configured price leaves a server (AU14, H§9 row §7.2).
        let team = self.team_label.is_some();
        SessionStatus {
            session: self.id.clone(),
            profile: self.profile.as_ref().map(|p| p.name.clone()),
            work: self.work.clone(),
            used_context: l.used_context,
            effective_window,
            compact: l.compact,
            cache_read_share: (total > 0.0).then(|| u.cache_read as f64 / total),
            expires_at: String::new(),
            usage_note: self.usage_note.clone(),
            model,
            context_window,
            threshold,
            tokens_in: Some(l.spend.tokens_in),
            tokens_out: Some(l.spend.tokens_out),
            spend_usd: Some(l.spend.usd),
            spend_notional: Some(self.mode == LaunchMode::Login || team),
            requests_total: Some(l.spend.requests_total),
            requests_priced: Some(l.spend.requests_priced),
            mode: Some(self.mode),
            team_session: Some(team),
            requests_in_flight: Some(l.requests_in_flight),
            last_request_end: l.last_request_end.map(rfc3339),
            main_provider: None,
            main_provider_kind: None,
            quota_used_percent: l.codex_quota.map(|q| q.used_percent),
            quota_resets_at: l.codex_quota.and_then(|q| q.resets_at),
            genai_model_reads: l.genai_model_reads,
        }
    }

    /// Records an authenticated `GET /genai/v1beta/models` request with `auth_method=gateway` in `User-Agent` (AP§8.3 step 3).
    pub(crate) fn note_genai_model_read(&self) {
        let mut l = lock(&self.live);
        l.genai_model_reads = l.genai_model_reads.saturating_add(1);
    }

    /// Configures the `ResumeTransportStore` directory and native history store path checked for genai admission (AP§9.3).
    pub(crate) fn set_genai_admission(&self, resume_store_dir: PathBuf, history_store: String) {
        *lock(&self.genai_admission) = Some((resume_store_dir, history_store));
    }

    /// In-memory half of AP§9.3 genai conversation admission check (read-only; never admits).
    /// Returns `Ok(true)` if admitted, `Ok(false)` if refused (no `root_cascade_id`), or `Err((dir, history_store, key_id))`
    /// if the caller must check the persisted `ResumeTransportStore`.
    pub(crate) fn check_genai_admission_memory(&self, root_id: Option<&str>, has_model_turn: bool) -> Result<bool, (PathBuf, String, String)> {
        if !has_model_turn {
            return Ok(true);
        }
        let Some(id) = root_id else {
            return Ok(false);
        };
        let key_id = id.to_ascii_lowercase();
        if lock(&self.live).admitted_conversations.contains(&key_id) {
            return Ok(true);
        }
        match lock(&self.genai_admission).clone() {
            Some((dir, history_store)) => Err((dir, history_store, key_id)),
            None => Ok(false),
        }
    }

    /// Caches a conversation ID verified from `ResumeTransportStore` as admitted in memory (AP§9.3).
    pub(crate) fn admit_genai_conversation(&self, key_id: String) {
        lock(&self.live).admitted_conversations.insert(key_id);
    }

    /// Replaces the stored Codex seven-day window (the proxy calls it for a served `codex` response that has one).
    pub(crate) fn set_codex_quota(&self, q: CodexQuota) {
        lock(&self.live).codex_quota = Some(q);
    }

    /// Sets or clears the compaction override (§10.2.4); returns the new value.
    pub(crate) fn update_compact(&self, w: Option<WindowArg>) -> Option<WindowArg> {
        lock(&self.live).compact = w;
        w
    }

    /// Merges `s` and optionally clears `learn_capture` (`{"learn_capture": null}`), returning the full settings.
    pub(crate) fn update_settings(&self, s: &SessionSettings, clear_learn_capture: bool) -> SessionSettings {
        let mut l = lock(&self.live);
        if let Some(c) = s.redaction_content {
            l.settings.redaction_content = Some(c);
        }
        if clear_learn_capture {
            l.learn_capture_override = None;
            l.settings.learn_capture = None;
        } else if let Some(b) = s.learn_capture {
            l.learn_capture_override = Some(b);
            l.settings.learn_capture = Some(b);
        }
        l.settings.clone()
    }
}

/// One accepted model request (AU91): `requests_in_flight` counts it from `begin` until this value drops; the
/// drop sets `last_request_end` to the clock's UTC time.
pub(crate) struct InFlight {
    session: Arc<SessionState>,
    clock: Arc<dyn Clock>,
}

impl InFlight {
    pub(crate) fn begin(session: &Arc<SessionState>, clock: &Arc<dyn Clock>) -> InFlight {
        lock(&session.live).requests_in_flight += 1;
        InFlight { session: session.clone(), clock: clock.clone() }
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut l = lock(&self.session.live);
        l.requests_in_flight -= 1;
        l.last_request_end = Some(self.clock.utc());
    }
}

enum Liveness {
    Active,
    Suspended,
}

/// §7.2: a team session is suspended after `SUSPEND_AFTER` without a heartbeat; no session expires by idle time.
fn liveness(last_heartbeat: Instant, team: bool, now: Instant) -> Liveness {
    if team && now.saturating_duration_since(last_heartbeat) > SUSPEND_AFTER {
        return Liveness::Suspended;
    }
    Liveness::Active
}

const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// `prefix` + 43 base62 characters (§7.2: `zyg_s_` session tokens, `zyg_t_` team tokens).
pub(crate) fn random_token(prefix: &str) -> String {
    let mut t = String::with_capacity(prefix.len() + 43);
    t.push_str(prefix);
    for _ in 0..43 {
        t.push(ALPHABET[rand::random_range(0..ALPHABET.len())] as char);
    }
    t
}

pub(crate) fn sha256(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}

/// The toggle keys of the registry that a profile can set, in `toggle_keys` order: the modules of `Module::ALL`, then
/// the plugin toggles (FM§6.3, PH§6.13).
pub(crate) fn profile_keys() -> impl Iterator<Item = &'static str> {
    zygo_core::module::toggle_keys().into_iter().filter(|k| k.profile).map(|k| k.key)
}

/// `base` with each feature the profile sets (validated: booleans only) laid over it.
fn profile_features(base: &Features, p: Option<&Profile>) -> Features {
    let mut f = base.clone();
    let Some(t) = p.and_then(|p| p.features.as_ref()) else { return f };
    for k in profile_keys() {
        if let Some(v) = t.get(k).and_then(|v| v.as_bool()) {
            f.set_toggle(k, v);
        }
    }
    if let Some(v) = t.get("redaction").and_then(|r| r.get("content")).and_then(|v| v.as_bool()) {
        f.redaction.content = v;
    }
    f
}

pub(crate) struct Sessions {
    clock: Arc<dyn Clock>,
    pool: Arc<CachePool>,
    map: Mutex<HashMap<String, Arc<SessionState>>>,
    usage_note: Option<String>,
    learn_dir: Option<PathBuf>,
}

impl Sessions {
    /// `redaction_cache_mib`: `[proxy] redaction_cache_mib` of the config at start (a restart changes it).
    pub(crate) fn new(redaction_cache_mib: u64, clock: Arc<dyn Clock>, usage_note: Option<String>, learn_dir: Option<PathBuf>) -> Sessions {
        let pool = CachePool::new(cache_total_bytes(redaction_cache_mib), SESSION_CAP_BYTES);
        Sessions { clock, pool, map: Mutex::new(HashMap::new()), usage_note, learn_dir }
    }

    /// `cfg`: the serving config of this request's snapshot; the session keeps it. `still_valid` runs under the
    /// lock `retain_labels` takes, just before the insert: false → `token_invalid` and no session (N16 round 2).
    pub(crate) fn create(
        &self,
        req: SessionRequest,
        team_label: Option<String>,
        cfg: &Arc<Merged>,
        still_valid: &dyn Fn() -> bool,
    ) -> Result<SessionGrant, ZygoError> {
        let c = &cfg.config;
        let mut profile_warning = None;
        // The client's model API dialect (`ClientSpec::dialect`): the profile check and the session's model list.
        let dialect = req.agent.spec().dialect;
        let profile = match req.profile {
            Some(_) if dialect.is_none() => {
                profile_warning = Some("Profile validation is unavailable for this client".into());
                None
            }
            Some(p) => match validate(&p, &c.role, &c.main_role, &c.catalog.view(), dialect.expect("dialect checked above"), &req.known_plugins) {
                Ok(()) => Some(p),
                Err(v) => {
                    profile_warning = Some(v.to_string());
                    None
                }
            },
            None => None,
        };
        let model_of = |role: &str, r: &Role| profile.as_ref().and_then(|p| p.overrides.get(role)).cloned().unwrap_or_else(|| r.model.clone());
        let roles: BTreeMap<String, Role> = c
            .role
            .iter()
            .filter(|(name, _)| !profile.as_ref().is_some_and(|p| p.disabled.contains(name)))
            .map(|(name, r)| (name.clone(), Role { model: model_of(name, r), ..r.clone() }))
            .collect();
        let models =
            c.catalog.view().models.into_iter().filter(|(_, v)| dialect.is_some_and(|d| v.dialects.contains(&d))).map(|(id, _)| id).collect();
        let config = SessionConfig {
            main_role: c.main_role.clone(),
            roles,
            custom_roles: profile.as_ref().map(|p| p.roles.clone()).unwrap_or_default(),
            models,
            guards: c.guards.clone(),
        };

        // §16.1 A1 and its N10 note; C4.
        let kept: Vec<StoredValue> = req.stored_values.into_iter().filter(|v| v.expose().len() >= MIN_VALUE_BYTES).collect();
        let mut redaction_note = None;
        let compiled = match compile_with_store(&c.redaction, &kept) {
            Ok(x) => Ok(x),
            Err(_) if !kept.is_empty() => {
                eprintln!("zygo: warning: act-lite secret store exceeded regex size limit; falling back to built-in redaction patterns");
                redaction_note = Some(REDACTION_NOTE.to_string());
                compile(&c.redaction)
            }
            Err(e) => Err(e),
        }
        .map_err(|_| ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_redaction_unavailable", "redaction patterns do not build"))?;
        drop(kept);
        let redaction = Redaction {
            compiled,
            secret_cache: Mutex::new(SessionCache::new(self.pool.clone())),
            content_cache: Mutex::new(SessionCache::new(self.pool.clone())),
        };

        let id = ulid();
        let token = random_token("zyg_s_");
        let now = self.clock.now();
        let state = Arc::new(SessionState {
            id: id.clone(),
            agent: req.agent,
            agent_version: req.agent_version,
            profile_features: profile_features(&c.features, profile.as_ref()),
            profile,
            mode: req.mode,
            repo: req.repo,
            work: req.work,
            team_label,
            cfg: cfg.clone(),
            config: config.clone(),
            redaction,
            pins: Mutex::new(BTreeMap::new()),
            token_sha256: sha256(&token),
            usage_note: self.usage_note.clone(),
            learn_dir: self.learn_dir.clone(),
            pane_learn_capture: req.pane_learn_capture,
            launch_learn_capture: req.learn_capture,
            live: Mutex::new(Live {
                last_heartbeat: now,
                compact: None,
                settings: SessionSettings::default(),
                usage: PromptUsage::default(),
                spend: Spend::default(),
                used_context: None,
                main_loop: None,
                requests_in_flight: 0,
                last_request_end: None,
                codex_quota: None,
                learn_capture_override: None,
                active_episode: false,
                genai_model_reads: 0,
                admitted_conversations: HashSet::new(),
                handoff_conversation: None,
                handoff_generation: 0,
                handoff_turns: 0,
            }),
            plugins: Mutex::new(Plugins { set_id: req.plugin_set, stages: None }),
            clock: self.clock.clone(),
            key_cache: Mutex::new(HashMap::new()),
            genai_admission: Mutex::new(None),
        });
        {
            let mut map = lock(&self.map);
            if !still_valid() {
                return Err(ZygoError::token_invalid());
            }
            map.insert(id.clone(), state);
        }
        Ok(SessionGrant {
            session: id,
            token,
            config,
            expires_at: String::new(),
            profile_warning,
            redaction_note,
            usage_note: self.usage_note.clone(),
        })
    }

    /// Stage 1 for session-token routes (§7.2). Call `accept` once the request is accepted.
    pub(crate) fn by_token(&self, id: &str, token: &str) -> Result<Arc<SessionState>, ZygoError> {
        let s = self.get(id).ok_or_else(ZygoError::session_unknown)?;
        if sha256(token) != s.token_sha256 {
            return Err(ZygoError::token_invalid());
        }
        let now = self.clock.now();
        self.locked(&s, |l| match liveness(l.last_heartbeat, s.team_label.is_some(), now) {
            Liveness::Active => Ok(()),
            Liveness::Suspended => Err(ZygoError::session_suspended()),
        })?;
        Ok(s)
    }

    /// The request on `s` is accepted: checks again that `s` is mapped and active (a session deleted or suspended
    /// since `by_token` is refused).
    pub(crate) fn accept(&self, s: &Arc<SessionState>) -> Result<(), ZygoError> {
        let now = self.clock.now();
        self.locked(s, |l| match liveness(l.last_heartbeat, s.team_label.is_some(), now) {
            Liveness::Active => Ok(()),
            Liveness::Suspended => Err(ZygoError::session_suspended()),
        })
    }

    /// Team route (§7.2 liveness): resumes a suspended session; its state is kept.
    pub(crate) fn heartbeat(&self, id: &str, label: &str) -> Result<(), ZygoError> {
        let s = self.owned(id, label)?;
        let now = self.clock.now();
        self.locked(&s, |l| {
            l.last_heartbeat = now;
            Ok(())
        })
    }

    pub(crate) fn delete(&self, id: &str, label: &str) -> Result<(), ZygoError> {
        let mut map = lock(&self.map);
        if !map.get(id).is_some_and(|s| s.team_label.as_deref() == Some(label)) {
            return Err(ZygoError::session_unknown());
        }
        map.remove(id);
        Ok(())
    }

    /// Reload (§7.2 N16 note): removes each session whose team label is not in `keep`; returns how many.
    pub(crate) fn retain_labels(&self, keep: &BTreeSet<String>) -> usize {
        let mut map = lock(&self.map);
        let before = map.len();
        map.retain(|_, s| s.team_label.as_ref().is_none_or(|l| keep.contains(l)));
        before - map.len()
    }

    pub(crate) fn get(&self, id: &str) -> Option<Arc<SessionState>> {
        lock(&self.map).get(id).cloned()
    }

    /// The session when `label` created it; else `session_unknown` (§7.2 note).
    fn owned(&self, id: &str, label: &str) -> Result<Arc<SessionState>, ZygoError> {
        self.get(id).filter(|s| s.team_label.as_deref() == Some(label)).ok_or_else(ZygoError::session_unknown)
    }

    /// Runs `f` on the live state of `s` while `s` is still mapped at its id: a session deleted after `get` is
    /// unknown. Lock order: `map`, then `live`.
    fn locked<R>(&self, s: &Arc<SessionState>, f: impl FnOnce(&mut Live) -> Result<R, ZygoError>) -> Result<R, ZygoError> {
        let map = lock(&self.map);
        if !map.get(&s.id).is_some_and(|cur| Arc::ptr_eq(cur, s)) {
            return Err(ZygoError::session_unknown());
        }
        let mut l = lock(&s.live);
        f(&mut l)
    }
}

/// `[proxy] redaction_cache_mib` in bytes.
fn cache_total_bytes(mib: u64) -> usize {
    usize::try_from(mib).unwrap_or(usize::MAX).saturating_mul(1 << 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_total_bytes_saturates() {
        assert_eq!(cache_total_bytes(256), 256 << 20);
        assert_eq!(cache_total_bytes(u64::MAX), usize::MAX);
        assert_eq!(cache_total_bytes(1 << 44), usize::MAX);
    }

    /// `profile_features` takes a toggle key exactly when its `profile` flag is set (FM-2, D54 d): called directly,
    /// because `create` runs `validate` first and drops a profile with any other key.
    #[test]
    fn togglekeys_profile_features_takes_a_key_exactly_when_the_flag_is_set() {
        let keys = zygo_core::module::toggle_keys();
        assert!(keys.iter().any(|k| k.profile) && keys.iter().any(|k| !k.profile), "both flag values occur: {keys:?}");
        let base = Features::default();
        for k in &keys {
            let features = toml::Table::from_iter([(k.key.to_string(), toml::Value::Boolean(!k.default))]);
            let p = Profile { name: "p".into(), features: Some(features), ..Default::default() };
            let f = profile_features(&base, Some(&p));
            let want = if k.profile { !k.default } else { k.default };
            assert_eq!(f.toggle(k.key), Some(want), "key {}", k.key);
            for o in keys.iter().filter(|o| o.key != k.key) {
                assert_eq!(f.toggle(o.key), Some(o.default), "other key {} with {}", o.key, k.key);
            }
        }
    }
}
