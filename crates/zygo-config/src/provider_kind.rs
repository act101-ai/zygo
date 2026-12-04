//! The auth method of a provider entry (auth providers design A§5.1, A-D17).

use std::fmt;

use serde::{Deserialize, Serialize};
use zygo_core::Dialect;

/// The kind of a `[provider.<name>]` entry: how zygo gets its credential. Config text `api-key`, `claude`, `codex`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// A key from `env:` or `keychain:`, or no key for a local endpoint. Base URL and dialects come from the entry.
    #[default]
    ApiKey,
    /// The client's own Claude login (A§5.5).
    Claude,
    /// A ChatGPT login from the account's `auth.json` (A§5.6).
    Codex,
}

/// The base URL and dialects that a kind fixes; the entry may not set them (A§5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixed {
    pub base_url: &'static str,
    pub dialects: &'static [Dialect],
}

impl ProviderKind {
    /// The config text of the kind.
    pub fn name(self) -> &'static str {
        match self {
            ProviderKind::ApiKey => "api-key",
            ProviderKind::Claude => zygo_core::paths::CLAUDE_KIND,
            ProviderKind::Codex => "codex",
        }
    }

    /// A login of a subscription, not a key: its routes have no price and cost 0 (A-D28).
    pub fn is_subscription(self) -> bool {
        matches!(self, ProviderKind::Claude | ProviderKind::Codex)
    }

    /// The fixed base URL and dialects of the kind; `None` for `api-key` (the entry sets them). The `codex` backend
    /// and its dialect are the facts of premise PA1 (`fixtures/codex-login/result.json`, `pa1.base_url`).
    pub fn fixed(self) -> Option<Fixed> {
        match self {
            ProviderKind::Claude => Some(Fixed { base_url: "https://api.anthropic.com", dialects: &[Dialect::Anthropic] }),
            ProviderKind::Codex => Some(Fixed { base_url: "https://chatgpt.com/backend-api/codex", dialects: &[Dialect::Openai] }),
            ProviderKind::ApiKey => None,
        }
    }

    /// Whether an entry of this kind may set `base_url` and `dialects`.
    pub fn takes_endpoint(self) -> bool {
        self == ProviderKind::ApiKey
    }

    /// Whether an entry of this kind may set `key`.
    pub fn takes_key(self) -> bool {
        self == ProviderKind::ApiKey
    }

    /// Whether an entry of this kind may set `account` (A§4: a `codex` account is a `CODEX_HOME`; a Claude account
    /// is chosen per session, A§5.5).
    pub fn takes_account(self) -> bool {
        self == ProviderKind::Codex
    }
}

impl fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
