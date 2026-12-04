//! The `api-key` kind (A§5.1): a key from `env:` or `keychain:`, or no key for a local endpoint. The header follows
//! the upstream dialect.

use http::{HeaderMap, HeaderValue};
use zygo_config::{Dialect, Provider};

use super::{Credential, Missing, ProviderKind, RequestCtx};

pub(super) struct ApiKey;

impl ProviderKind for ApiKey {
    /// No `key`: no credential. A `key` that does not resolve: `Missing::NoKey`.
    fn credential(&self, p: &Provider, ctx: &RequestCtx) -> Result<Credential, Missing> {
        match &p.key {
            None => Ok(Credential::none()),
            Some(r) => ctx.keys.resolve(r).map(Credential::new).ok_or(Missing::NoKey),
        }
    }

    /// Each vendor's scheme: `x-api-key` for `anthropic`, `authorization: Bearer` otherwise. A key that is no valid
    /// header value is not sent.
    fn headers(&self, c: &Credential, d: Dialect) -> HeaderMap {
        let mut out = HeaderMap::new();
        let Some(k) = c.secret() else { return out };
        let (name, value) = match d {
            Dialect::Anthropic => ("x-api-key", HeaderValue::from_str(k.expose())),
            Dialect::Openai | Dialect::OpenaiChat => ("authorization", HeaderValue::from_str(&format!("Bearer {}", k.expose()))),
        };
        if let Ok(mut v) = value {
            v.set_sensitive(true);
            out.insert(name, v);
        }
        out
    }
}
