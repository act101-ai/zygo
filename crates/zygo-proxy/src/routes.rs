//! The router: session API (§7.2, §10.2.4, §17.1) and fallbacks (§7.3).

use std::sync::Arc;

use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use bytes::{Bytes, BytesMut};
use http::{HeaderMap, StatusCode, Uri};
use serde::Deserialize;
use serde_json::{json, Value};
use zygo_core::overrides::Overrides;

use zygo_config::check::SUBSCRIPTION_LOCAL_ONLY;
use zygo_config::Dialect;
use zygo_usage::{RequestRow, Store};

use crate::errors::{genai_error, ZygoError};
use crate::forward;
use crate::identity::{authenticate, model_identity, team_label};
use crate::models;
use crate::pipeline::ModelRoute;
use crate::server::App;
use crate::session::{LaunchMode, SessionRequest, SessionSettings, SessionState, WindowArg, WINDOW_MAX, WINDOW_MIN};
use crate::team::{PluginsReply, TeamConfigReply};

/// Request body limit (§7.3).
const BODY_LIMIT: usize = 32 << 20;

type Reply = Result<Response, ZygoError>;

pub(crate) fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/zygo/sessions", post(create))
        .route("/v1/zygo/sessions/{id}", delete(end))
        .route("/v1/zygo/sessions/{id}/heartbeat", post(heartbeat))
        .route("/v1/zygo/sessions/{id}/compact", post(set_compact).delete(clear_compact))
        .route("/v1/zygo/sessions/{id}/status", get(status))
        .route("/v1/zygo/sessions/{id}/conversation", post(start_conversation))
        .route("/v1/zygo/sessions/{id}/settings", patch(settings))
        .route("/v1/zygo/sessions/{id}/requests", get(requests))
        .route("/v1/zygo/config", get(team_config))
        .route("/v1/zygo/plugins", get(plugins))
        .route("/anthropic/v1/messages", post(messages))
        .route("/anthropic/v1/messages/count_tokens", post(count_tokens))
        .route("/anthropic/v1/models", get(models))
        .route("/openai/v1/responses", post(responses))
        .route("/openai/v1/chat/completions", post(not_in_v1))
        .route("/openai/v1/models", get(openai_models))
        .route("/genai/v1beta/models", get(genai_models))
        .route("/genai/v1beta/models/{*rest}", post(genai_model_post))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .with_state(app)
}

async fn healthz() -> &'static str {
    "ok"
}

/// The error shape of a fallback reply: OpenAI for `/openai/v1` and each path under `/openai/v1/` (K§6.4.1), else
/// Anthropic (so `/openai/v1x/…` and `/openai/v10/…` stay Anthropic).
fn path_dialect(uri: &Uri) -> Dialect {
    let p = uri.path();
    if p == "/openai/v1" || p.starts_with("/openai/v1/") {
        Dialect::Openai
    } else {
        Dialect::Anthropic
    }
}

fn is_genai_path(uri: &Uri) -> bool {
    let p = uri.path();
    p == "/genai" || p.starts_with("/genai/")
}

async fn not_found(uri: Uri) -> Response {
    if is_genai_path(&uri) {
        return genai_error(StatusCode::NOT_FOUND, "no such route");
    }
    ZygoError::new(StatusCode::NOT_FOUND, "zygo_not_found", "no such route").response(path_dialect(&uri))
}

/// The v2 route `POST /openai/v1/chat/completions` (§7.6, K§3), with no identity check.
async fn not_in_v1() -> Response {
    let e = ZygoError::new(StatusCode::NOT_FOUND, "zygo_route_not_in_v1", "this route is not in zygo v1");
    (e.status, Json(e.body(Dialect::Openai))).into_response()
}

async fn method_not_allowed(uri: Uri) -> Response {
    if is_genai_path(&uri) {
        return genai_error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }
    ZygoError::new(StatusCode::METHOD_NOT_ALLOWED, "zygo_method_not_allowed", "method not allowed").response(path_dialect(&uri))
}

/// Reads the body after stage 1 (the handlers authenticate first), under `BODY_LIMIT`. `app.body_idle` bounds each wait
/// for a chunk (§7 note 2026-11-19, N60 review); a stall is an unreadable body.
async fn read_body(app: &App, req: Request) -> Result<Bytes, ZygoError> {
    let mut buf = BytesMut::new();
    let mut permits: Vec<tokio::sync::OwnedSemaphorePermit> = Vec::new();
    let mut s = req.into_body().into_data_stream();
    while let Some(c) = forward::next_within(&mut s, app.body_idle).await {
        let c = c.map_err(|_| ZygoError::bad_request("unreadable body"))?;
        if buf.len() + c.len() > BODY_LIMIT {
            return Err(ZygoError::new(StatusCode::PAYLOAD_TOO_LARGE, "zygo_body_too_large", "request body over 32 MiB"));
        }
        if let Ok(n) = u32::try_from(c.len())
            && n > 0
        {
            let wait = app.body_idle.unwrap_or(std::time::Duration::from_secs(30));
            match tokio::time::timeout(wait, app.inflight.clone().acquire_many_owned(n)).await {
                Ok(Ok(p)) => permits.push(p),
                _ => return Err(ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_overloaded", "proxy in-flight limit reached")),
            }
        }
        buf.extend_from_slice(&c);
    }
    Ok(buf.freeze())
}

/// The `{id}` path segment; a rejection (e.g. not UTF-8) uses the §7.3 error shape.
fn path_id(p: Result<Path<String>, PathRejection>) -> Result<String, ZygoError> {
    p.map(|Path(id)| id).map_err(|_| ZygoError::bad_request("invalid session id"))
}

/// Refuses a key of a JSON object outside `allowed`, naming it (§7.3 note: a field name, never a value).
fn known_fields(v: &Value, allowed: &[&str]) -> Result<(), ZygoError> {
    match v.as_object().and_then(|o| o.keys().find(|k| !allowed.contains(&k.as_str()))) {
        // Escaped so the message stays one line.
        Some(key) => Err(ZygoError::bad_request(format!("unknown field `{}`", key.escape_debug()))),
        None => Ok(()),
    }
}

/// Session-token routes: the header id must equal the path id (§7.2 note), then stage 1.
fn session(app: &App, h: &HeaderMap, id: &str) -> Result<Arc<SessionState>, ZygoError> {
    if h.get("x-zygo-session").and_then(|v| v.to_str().ok()) != Some(id) {
        return Err(ZygoError::token_invalid());
    }
    authenticate(h, &app.sessions)
}

fn label(app: &App, h: &HeaderMap) -> Result<String, ZygoError> {
    team_label(h, app.served().team.as_deref())
}

/// `SessionRequest` fields over HTTP (§7.2).
const SESSION_REQUEST_FIELDS: &[&str] = &["agent", "agent_version", "profile", "mode", "repo", "work", "pane_learn_capture", "learn_capture"];

async fn create(State(app): State<Arc<App>>, req: Request) -> Reply {
    let snap = app.served();
    let label = team_label(req.headers(), snap.team.as_deref())?;
    let headers = req.headers().clone();
    let b = read_body(&app, req).await?;
    let bad = || ZygoError::bad_request("invalid session request");
    let v: Value = serde_json::from_slice(&b).map_err(|_| bad())?;
    known_fields(&v, SESSION_REQUEST_FIELDS)?;
    let mut r: SessionRequest = serde_json::from_value(v).map_err(|_| bad())?;
    // A§5.9, D2: a login is a subscription credential, and it never passes through a shared server (§12.1).
    if r.mode == LaunchMode::Login {
        return Err(ZygoError::new(StatusCode::FORBIDDEN, "zygo_subscription_local_only", SUBSCRIPTION_LOCAL_ONLY));
    }
    // Serve mode: the server's own plugin list (N10 review).
    r.known_plugins = snap.known_plugins.clone();
    // A reload during the body read can revoke the token: checked again under the session lock (N16 round 2).
    let still_valid = || team_label(&headers, app.served().team.as_deref()).is_ok_and(|l| l == label);
    let grant = app.sessions.create(r, Some(label.clone()), &snap.cfg, &still_valid)?;
    // PH§6.12 (D24): the stages of the team config's plugins in this snapshot; the client learns the token from this
    // reply, so no request of the session runs before them.
    if let (Some(t), Some(s)) = (snap.stages.clone(), app.sessions.get(&grant.session)) {
        let (id, db) = (grant.session.clone(), app.usage_db.clone());
        let stages = tokio::task::spawn_blocking(move || t.session(&id, db.as_deref()).map(|st| (t.set_id.clone(), st))).await;
        match stages {
            Ok(Some((set_id, st))) => s.set_plugins(Some(set_id), Some(Arc::new(st))),
            // No engine: the set id still goes on each row; no stage runs.
            Ok(None) => s.set_plugins(snap.stages.as_ref().map(|t| t.set_id.clone()), None),
            Err(e) => match e.try_into_panic() {
                Ok(p) => std::panic::resume_unwind(p),
                // The runtime is stopping: the session ends, the client gets no grant.
                Err(_) => {
                    let _ = app.sessions.delete(&grant.session, &label);
                    return Err(crate::provider::unavailable());
                }
            },
        }
    }
    Ok(Json(grant).into_response())
}

/// §7.2 team layer; no provider data.
async fn team_config(State(app): State<Arc<App>>, h: HeaderMap) -> Reply {
    let snap = app.served();
    team_label(&h, snap.team.as_deref())?;
    Ok(Json(TeamConfigReply::from_merged(&snap.cfg)).into_response())
}

/// §15.3.
async fn plugins(State(app): State<Arc<App>>, h: HeaderMap) -> Reply {
    let snap = app.served();
    team_label(&h, snap.team.as_deref())?;
    Ok(Json(PluginsReply::from_merged(&snap.cfg)).into_response())
}

/// §7.3, §14: the usage rows of a session of the caller's label, after its queued rows (at most `rows_wait`; Q2). No id can be discovered: a session or row of
/// another label, or an id with no live session and no rows, is `session_unknown`. Provider names and prices never
/// leave the server (§7.2): `provider` goes out empty and `estimated_usd` 0.
async fn requests(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, h: HeaderMap) -> Reply {
    let id = path_id(id)?;
    let label = team_label(&h, app.served().team.as_deref())?;
    let live = app.sessions.get(&id);
    if live.as_ref().is_some_and(|s| s.team_label.as_deref() != Some(label.as_str())) {
        return Err(ZygoError::session_unknown());
    }
    let unavailable = || ZygoError::new(StatusCode::SERVICE_UNAVAILABLE, "zygo_usage_unavailable", "usage database unavailable");
    let (db, usage, rows_wait) = (app.usage_db.clone(), app.usage.clone(), app.rows_wait);
    let (rows, plugin_sets, complete) = tokio::task::spawn_blocking(move || {
        // Q2: the rows still queued for the writer, at most `rows_wait`; `complete` says whether none is left.
        let complete = usage.flush(&id, rows_wait);
        match db {
            None => Ok((Vec::new(), Vec::new(), complete)),
            Some(p) => Store::open(&p).and_then(|s| {
                let rows = s.requests_for_session(&id)?;
                let mut seen = std::collections::BTreeSet::new();
                let mut sets = Vec::new();
                for r in &rows {
                    if let Some(ps) = &r.plugin_set
                        && seen.insert(ps.clone())
                        && let Ok(items) = s.plugin_set(ps)
                        && !items.is_empty()
                    {
                        sets.push(items);
                    }
                }
                Ok((rows, sets, complete))
            }),
        }
    })
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?;
    if rows.iter().any(|r| r.token_label.as_deref() != Some(label.as_str())) || (live.is_none() && rows.is_empty()) {
        return Err(ZygoError::session_unknown());
    }
    let rows: Vec<RequestRow> = rows.into_iter().map(|r| RequestRow { provider: String::new(), estimated_usd: 0.0, ..r }).collect();
    let body = if plugin_sets.is_empty() {
        json!({ "requests": rows, "complete": complete })
    } else {
        json!({ "requests": rows, "plugin_sets": plugin_sets, "complete": complete })
    };
    Ok(Json(body).into_response())
}

async fn heartbeat(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, h: HeaderMap) -> Reply {
    let id = path_id(id)?;
    let label = label(&app, &h)?;
    app.sessions.heartbeat(&id, &label)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn end(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, h: HeaderMap) -> Reply {
    let id = path_id(id)?;
    let label = label(&app, &h)?;
    app.sessions.delete(&id, &label)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn window_reply(w: Option<WindowArg>) -> Response {
    Json(json!({ "window": w })).into_response()
}

async fn set_compact(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, req: Request) -> Reply {
    let s = session(&app, req.headers(), &path_id(id)?)?;
    let b = read_body(&app, req).await?;
    let bad = || ZygoError::bad_request("window must be a number from 100000 to 10000000 or \"off\"");
    let v: Value = serde_json::from_slice(&b).map_err(|_| bad())?;
    known_fields(&v, &["window"])?;
    let w = v.get("window").ok_or_else(bad).and_then(|w| WindowArg::deserialize(w).map_err(|_| bad()))?;
    if let WindowArg::Tokens(n) = w
        && !(WINDOW_MIN..=WINDOW_MAX).contains(&n)
    {
        return Err(bad());
    }
    app.sessions.accept(&s)?;
    Ok(window_reply(s.update_compact(Some(w))))
}

async fn clear_compact(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, h: HeaderMap) -> Reply {
    let s = session(&app, &h, &path_id(id)?)?;
    app.sessions.accept(&s)?;
    Ok(window_reply(s.update_compact(None)))
}

async fn status(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, h: HeaderMap) -> Reply {
    let s = session(&app, &h, &path_id(id)?)?;
    app.sessions.accept(&s)?;
    let mut reply = serde_json::to_value(s.reply(&app.served().cfg, &*app.keys)).expect("status serializes");
    reply["handoff_turns"] = json!(s.handoff_turns());
    Ok(Json(reply).into_response())
}

async fn start_conversation(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, req: Request) -> Reply {
    let s = session(&app, req.headers(), &path_id(id)?)?;
    let body = read_body(&app, req).await?;
    let value: Value = serde_json::from_slice(&body).map_err(|_| ZygoError::bad_request("invalid conversation"))?;
    known_fields(&value, &["id"])?;
    let conversation =
        value.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).ok_or_else(|| ZygoError::bad_request("invalid conversation id"))?;
    app.sessions.accept(&s)?;
    s.start_conversation(conversation);
    Ok(Json(json!({})).into_response())
}

async fn settings(State(app): State<Arc<App>>, id: Result<Path<String>, PathRejection>, req: Request) -> Reply {
    let s = session(&app, req.headers(), &path_id(id)?)?;
    let b = read_body(&app, req).await?;
    let not_object = || ZygoError::bad_request("settings must be a JSON object");
    let v: Value = serde_json::from_slice(&b).map_err(|_| not_object())?;
    let Some(obj) = v.as_object() else { return Err(not_object()) };
    known_fields(&v, &["redaction_content", "learn_capture"])?;
    if obj.get("redaction_content").is_some_and(|x| !x.is_boolean()) {
        return Err(ZygoError::bad_request("redaction_content must be true or false"));
    }
    let clear_learn_capture = match obj.get("learn_capture") {
        None => false,
        Some(Value::Null) => true,
        Some(Value::Bool(_)) => false,
        Some(_) => return Err(ZygoError::bad_request("learn_capture must be true, false, or null")),
    };
    let new: SessionSettings = serde_json::from_value(v).map_err(|_| ZygoError::bad_request("invalid settings payload"))?;
    // §6.1 layer 7: the limits of the serving config.
    app.served()
        .cfg
        .with_overrides(&Overrides { redaction_content: new.redaction_content, learn_capture: new.learn_capture, ..Default::default() })
        .map_err(|r| ZygoError::new(StatusCode::FORBIDDEN, "zygo_setting_refused", r.to_string()))?;
    app.sessions.accept(&s)?;
    Ok(Json(s.update_settings(&new, clear_learn_capture)).into_response())
}

// ---- model routes (§7.3, §7.4) ----

/// Stage 1 before the body is read.
async fn model_route(app: Arc<App>, route: ModelRoute, req: Request) -> Response {
    match model_identity(req.headers(), &app.sessions) {
        Ok(s) => forward::handle(app, s, route, req).await,
        Err(e) => e.response(route.dialect()),
    }
}

async fn messages(State(app): State<Arc<App>>, req: Request) -> Response {
    model_route(app, ModelRoute::Messages, req).await
}

async fn count_tokens(State(app): State<Arc<App>>, req: Request) -> Response {
    model_route(app, ModelRoute::CountTokens, req).await
}

async fn responses(State(app): State<Arc<App>>, req: Request) -> Response {
    model_route(app, ModelRoute::Responses, req).await
}

async fn models(State(app): State<Arc<App>>, h: HeaderMap) -> Reply {
    let s = model_identity(&h, &app.sessions)?;
    app.sessions.accept(&s)?;
    Ok(Json(models::list(&s, &app.served().cfg, Dialect::Anthropic)).into_response())
}

/// `GET /openai/v1/models`: the session's role list in the shape Codex lists (K§6.4.1); errors in the OpenAI shape.
async fn openai_models(State(app): State<Arc<App>>, h: HeaderMap) -> Response {
    match model_identity(&h, &app.sessions).and_then(|s| app.sessions.accept(&s).map(|()| s)) {
        Ok(s) => Json(models::list_openai(&s)).into_response(),
        Err(e) => e.response(Dialect::Openai),
    }
}

/// `GET /genai/v1beta/models`: the session's usable roles with their limits (AP§7.2); errors in Gemini form (AP§7.1).
/// Counts requests whose `User-Agent` contains `auth_method=gateway` for the launch proof (AP§8.3 step 3).
async fn genai_models(State(app): State<Arc<App>>, h: HeaderMap) -> Response {
    match model_identity(&h, &app.sessions).and_then(|s| app.sessions.accept(&s).map(|()| s)) {
        Ok(s) => {
            if h.get_all(http::header::USER_AGENT).iter().filter_map(|v| v.to_str().ok()).any(|ua| ua.contains("auth_method=gateway")) {
                s.note_genai_model_read();
            }
            Json(models::list_genai(&s, &app.served().cfg)).into_response()
        }
        Err(e) => genai_error(e.status, &e.message),
    }
}

/// `POST /genai/v1beta/models/<model>:streamGenerateContent` and `:generateContent` (AP§7.1). Other methods under
/// `/genai/v1beta/models/` return 404 in Gemini error form.
async fn genai_model_post(State(app): State<Arc<App>>, rest: Result<Path<String>, PathRejection>, req: Request) -> Response {
    let Ok(Path(rest)) = rest else {
        return genai_error(StatusCode::NOT_FOUND, "no such route");
    };
    let (raw_model, stream) = if let Some(m) = rest.strip_suffix(":streamGenerateContent") {
        (m, true)
    } else if let Some(m) = rest.strip_suffix(":generateContent") {
        (m, false)
    } else {
        return genai_error(StatusCode::NOT_FOUND, "no such route");
    };
    let model = raw_model.strip_prefix("models/").unwrap_or(raw_model);
    if model.is_empty() || model.contains('/') {
        return genai_error(StatusCode::NOT_FOUND, "no such route");
    }
    match model_identity(req.headers(), &app.sessions) {
        Ok(s) => forward::handle_genai(app, s, model.to_owned(), stream, req).await,
        Err(e) => genai_error(e.status, &e.message),
    }
}
