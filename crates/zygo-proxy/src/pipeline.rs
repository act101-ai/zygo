//! The request stages (§7.3): context types, the `Stage` trait and the stage list.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use bytes::Bytes;
use http::{HeaderMap, StatusCode};
use serde_json::Value;
use zygo_config::{Dialect, Merged};

use crate::cache::CacheStage;
use crate::errors::ZygoError;
use crate::plugin_stage::PluginStage;
use crate::provider::{Candidate, KeyResolver, ProviderStage};
#[cfg(feature = "test-hooks")]
use crate::redact_stage::RedactLimits;
use crate::redact_stage::RedactStage;
use crate::resolve::{ResolveStage, Resolved};
use crate::session::SessionState;
use crate::tee::{SseLine, Usage};
use crate::window::WindowStage;

/// An adjustment code (§7.7): names and counts only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRoute {
    Messages,
    CountTokens,
    /// `POST /openai/v1/responses` (K§6.4).
    Responses,
    /// `POST /genai/v1beta/models/<role>:streamGenerateContent` (AP§7.1).
    Genai,
}

impl ModelRoute {
    /// The client's dialect on this route.
    pub fn dialect(self) -> Dialect {
        match self {
            ModelRoute::Responses => Dialect::Openai,
            ModelRoute::Messages | ModelRoute::CountTokens | ModelRoute::Genai => Dialect::Anthropic,
        }
    }
}

pub struct RequestCtx {
    pub session: Arc<SessionState>,
    /// The serving config now.
    pub cfg: Arc<Merged>,
    pub route: ModelRoute,
    /// The client's dialect.
    pub dialect: Dialect,
    /// The client's headers.
    pub headers: HeaderMap,
    /// The body as received.
    pub raw: Bytes,
    /// The body, parsed once.
    pub body: Value,
    /// A stage changed `body`, or `raw` repeats an object key (§7.3 note (a)): it is serialized again, else `raw` is sent.
    pub changed: bool,
    pub resolved: Option<Resolved>,
    pub candidates: Vec<Candidate>,
    pub adjustments: Vec<Adjustment>,
    /// Pattern id → count (N12); also set on a refusal, for the usage row.
    pub redactions: BTreeMap<String, u32>,
    pub redacted: bool,
    /// Arms the tee's line mode on a 2xx SSE response for WindowStage (N15).
    pub line_mode: bool,
    /// Arms the tee's line mode on a 2xx SSE response for PluginStage even when WindowStage is inactive.
    pub plugin_line_mode: bool,
}

/// C3: no header, body or key.
impl fmt::Debug for RequestCtx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestCtx")
            .field("route", &self.route)
            .field("dialect", &self.dialect)
            .field("changed", &self.changed)
            .field("resolved", &self.resolved)
            .field("adjustments", &self.adjustments)
            .finish()
    }
}

pub struct ResponseCtx {
    pub session: Arc<SessionState>,
    pub cfg: Arc<Merged>,
    /// The client's request headers.
    pub headers: HeaderMap,
    pub status: StatusCode,
    pub resolved: Resolved,
    pub provider: String,
    /// The client's route: on `Responses` the compact tool name is matched with the fixed §10.2.3 parse (K§6.4.5),
    /// else in the client's own form (`window::route_compact_tool`).
    pub route: ModelRoute,
    /// The upstream dialect.
    pub dialect: Dialect,
    /// The form of the body the tee and the response stages read: Openai only for a Responses upstream answering a
    /// Responses client (K§6.4.2 C3), else Anthropic.
    pub lines: Dialect,
    pub adjustments: Vec<Adjustment>,
    /// Upstream numbers, before any rewrite.
    pub usage: Usage,
    /// A zygo compact tool_use was seen (§10.2.3 trigger 2).
    pub compact_call: bool,
    /// A Responses call item was seen in a streamed `response.output_item.added` or `.done` (K§6.4.5 end of turn).
    pub call_item: bool,
    /// Whether WindowStage armed line rewriting on this response.
    pub window_armed: bool,
}

/// C3: no header.
impl fmt::Debug for ResponseCtx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseCtx")
            .field("status", &self.status)
            .field("resolved", &self.resolved)
            .field("provider", &self.provider)
            .field("route", &self.route)
            .field("dialect", &self.dialect)
            .field("lines", &self.lines)
            .field("adjustments", &self.adjustments)
            .field("usage", &self.usage)
            .field("compact_call", &self.compact_call)
            .field("call_item", &self.call_item)
            .finish()
    }
}

pub trait Stage: Send + Sync {
    fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError>;
    fn on_response_line(&self, _ctx: &mut ResponseCtx, _line: &mut SseLine) {}

    /// The concrete type of the stage, for the tests of `STAGES`.
    #[doc(hidden)]
    fn type_name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
}

/// What the rows of `STAGES` make their stages from: the inputs of the three constructors of `Pipeline`.
pub struct StageDeps {
    pub keys: Arc<dyn KeyResolver>,
    /// Hosts counted as loopback by stages 2 and 5.
    #[cfg(feature = "test-hooks")]
    pub test_hosts: Vec<String>,
    /// The redaction deadlines and panic hook.
    #[cfg(feature = "test-hooks")]
    pub limits: RedactLimits,
}

/// One stage of the pipeline: its name and the function that makes it.
pub struct StageRow {
    pub name: &'static str,
    pub make: fn(&StageDeps) -> Arc<dyn Stage>,
}

/// Stages 2 to 6 (§7.3), then the plugin stage (PH§6.3: after `redaction`, PH-C7), in order. Each pipeline holds each
/// row; no toggle adds or removes one.
pub const STAGES: &[StageRow] = &[
    StageRow { name: "resolution", make: make_resolution },
    StageRow { name: "meter", make: make_meter },
    StageRow { name: "cache", make: make_cache },
    StageRow { name: "provider", make: make_provider },
    StageRow { name: "redaction", make: make_redaction },
    StageRow { name: "plugin", make: make_plugin },
];

// Each `make_*` is one body for both builds and names its stage type once (`type S`); the `let s: S` holds the type, so
// only the choice of constructor depends on `test-hooks` (the `with_…` constructors exist only with it).

/// Stage 2 resolves every session's request (A§5.8: no stage of its own for a login-mode session).
fn make_resolution(_d: &StageDeps) -> Arc<dyn Stage> {
    type S = ResolveStage;
    let s: S = S {};
    Arc::new(s)
}

fn make_meter(_d: &StageDeps) -> Arc<dyn Stage> {
    type S = WindowStage;
    let s: S = S {};
    Arc::new(s)
}

fn make_cache(_d: &StageDeps) -> Arc<dyn Stage> {
    type S = CacheStage;
    let s: S = S {};
    Arc::new(s)
}

fn make_provider(d: &StageDeps) -> Arc<dyn Stage> {
    type S = ProviderStage;
    #[cfg(feature = "test-hooks")]
    let s: S = S::with_test_hosts(d.keys.clone(), d.test_hosts.clone());
    #[cfg(not(feature = "test-hooks"))]
    let s: S = S::new(d.keys.clone());
    Arc::new(s)
}

fn make_redaction(_d: &StageDeps) -> Arc<dyn Stage> {
    type S = RedactStage;
    #[cfg(feature = "test-hooks")]
    let s: S = S::with_limits(_d.limits.clone());
    #[cfg(not(feature = "test-hooks"))]
    let s: S = S::new();
    Arc::new(s)
}

/// The plugin stage runs the session's own stages; a session with none passes through it unchanged.
fn make_plugin(_d: &StageDeps) -> Arc<dyn Stage> {
    type S = PluginStage;
    let s: S = S {};
    Arc::new(s)
}

pub struct Pipeline {
    pub stages: Vec<Arc<dyn Stage>>,
}

impl Pipeline {
    /// The rows of `STAGES` (§7.3): resolution, meter, cache, provider, redaction, plugin.
    pub fn new(keys: Arc<dyn KeyResolver>) -> Pipeline {
        Pipeline::with(&StageDeps {
            keys,
            #[cfg(feature = "test-hooks")]
            test_hosts: Vec::new(),
            #[cfg(feature = "test-hooks")]
            limits: RedactLimits::default(),
        })
    }

    /// `new`, with `test_hosts` counted as loopback by stage 5.
    #[cfg(feature = "test-hooks")]
    pub fn with_test_hosts(keys: Arc<dyn KeyResolver>, test_hosts: Vec<String>) -> Pipeline {
        Pipeline::with(&StageDeps { keys, test_hosts, limits: RedactLimits::default() })
    }

    /// `with_test_hosts`, with the redaction deadlines and panic hook of `l`.
    #[cfg(feature = "test-hooks")]
    pub fn with_redact_limits(keys: Arc<dyn KeyResolver>, test_hosts: Vec<String>, l: RedactLimits) -> Pipeline {
        Pipeline::with(&StageDeps { keys, test_hosts, limits: l })
    }

    /// The one construction site: each row of `STAGES`, in order.
    fn with(d: &StageDeps) -> Pipeline {
        Pipeline { stages: STAGES.iter().map(|r| (r.make)(d)).collect() }
    }

    /// In order; the first error stops.
    pub fn on_request(&self, ctx: &mut RequestCtx) -> Result<(), ZygoError> {
        self.stages.iter().try_for_each(|s| s.on_request(ctx))
    }

    pub fn on_response_line(&self, ctx: &mut ResponseCtx, line: &mut SseLine) {
        for s in &self.stages {
            s.on_response_line(ctx, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_config::keys::Secret;
    use zygo_config::KeyRef;

    struct NoKeys;

    impl KeyResolver for NoKeys {
        fn resolve(&self, _r: &KeyRef) -> Option<Secret> {
            None
        }
    }

    fn keys() -> Arc<dyn KeyResolver> {
        Arc::new(NoKeys)
    }

    fn deps() -> StageDeps {
        StageDeps {
            keys: keys(),
            #[cfg(feature = "test-hooks")]
            test_hosts: vec!["test.invalid".to_string()],
            #[cfg(feature = "test-hooks")]
            limits: RedactLimits::default(),
        }
    }

    fn type_names(p: &Pipeline) -> Vec<&'static str> {
        p.stages.iter().map(|s| s.type_name()).collect()
    }

    fn row_type_names() -> Vec<&'static str> {
        let d = deps();
        STAGES.iter().map(|r| (r.make)(&d).type_name()).collect()
    }

    #[test]
    fn stages_names_are_the_order_of_section_7_3() {
        let names: Vec<&str> = STAGES.iter().map(|r| r.name).collect();
        assert_eq!(names, ["resolution", "meter", "cache", "provider", "redaction", "plugin"]);
    }

    #[test]
    fn stages_rows_make_their_stage_type() {
        let want = [
            std::any::type_name::<ResolveStage>(),
            std::any::type_name::<WindowStage>(),
            std::any::type_name::<CacheStage>(),
            std::any::type_name::<ProviderStage>(),
            std::any::type_name::<RedactStage>(),
            std::any::type_name::<PluginStage>(),
        ];
        assert_eq!(row_type_names(), want);
    }

    #[test]
    fn stages_each_constructor_holds_the_rows_in_table_order() {
        let rows = row_type_names();
        assert_eq!(rows.len(), 6);
        #[allow(unused_mut)]
        let mut pipelines = vec![("new", Pipeline::new(keys()))];
        #[cfg(feature = "test-hooks")]
        {
            pipelines.push(("with_test_hosts", Pipeline::with_test_hosts(keys(), vec!["test.invalid".to_string()])));
            pipelines.push(("with_redact_limits", Pipeline::with_redact_limits(keys(), vec!["test.invalid".to_string()], RedactLimits::default())));
        }
        for (name, p) in &pipelines {
            assert_eq!(p.stages.len(), 6, "{name}");
            assert_eq!(type_names(p), rows, "{name}");
        }
    }

    /// The tests run with `test-hooks` only: the release build must make each stage with the same text, so each `make_*`
    /// is one function that names its stage type once.
    #[test]
    fn stages_make_fns_are_one_body_for_both_builds() {
        let src = include_str!("pipeline.rs");
        let code = &src[..src.find("\n#[cfg(test)]\nmod tests").expect("test module")];
        assert_eq!(code.matches("fn make_").count(), STAGES.len(), "one `make_*` per row");
        let start = code.find("fn make_resolution").expect("make_resolution");
        let end = code.find("pub struct Pipeline").expect("Pipeline");
        let rows = &code[start..end];
        for ty in ["ResolveStage", "WindowStage", "CacheStage", "ProviderStage", "RedactStage", "PluginStage"] {
            assert_eq!(rows.matches(ty).count(), 1, "{ty} in the `make_*` functions: {rows}");
        }
    }

    #[test]
    fn stages_with_names_no_stage_type() {
        let src = include_str!("pipeline.rs");
        let start = src.find("fn with(").expect("fn with(");
        let open = start + src[start..].find('{').expect("body of `with`");
        let mut depth = 0usize;
        let mut end = open;
        for (i, c) in src[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        let body = &src[open..=end];
        for ty in ["ResolveStage", "WindowStage", "CacheStage", "ProviderStage", "RedactStage", "PluginStage"] {
            assert!(!body.contains(ty), "{ty} in `with`: {body}");
        }
        for word in ["if ", "if(", "filter"] {
            assert!(!body.contains(word), "{word:?} in `with`: {body}");
        }
        assert!(body.contains("STAGES"), "`with` does not read STAGES: {body}");
    }
}
