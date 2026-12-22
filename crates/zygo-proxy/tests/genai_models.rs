//! N4: `GET /genai/v1beta/models`, `list_genai`, `genai_error`, `/genai` 404/405 in Gemini form,
//! and `SessionStatus.genai_model_reads` (AP§7.1, AP§7.2, AP§7.4, AP§8.3 step 3).
//! Mock upstream on 127.0.0.1; no agent binary, no Google login, no network.

#[path = "support/responses.rs"]
mod support;

use std::collections::BTreeMap;
use std::time::Duration;

use http::StatusCode;
use serde_json::{json, Value};
use support::{Harness, MODEL};
use zygo_config::profile::Profile;
use zygo_config::{CustomRole, Dialect};
use zygo_core::Agent;
use zygo_proxy::client::SessionStatus;
use zygo_proxy::errors::genai_error;

const M: &str = "genai/v1beta/models";
const M_QUERY: &str = "genai/v1beta/models?pageSize=1000";

fn json_of(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(b)))
}

fn assert_gemini_error(status: StatusCode, body: &[u8], want_code: u16, want_status: &str) {
    assert_eq!(status.as_u16(), want_code, "body: {}", String::from_utf8_lossy(body));
    let v = json_of(body);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["error"], "{v}");
    let e = &v["error"];
    assert_eq!(e["code"], want_code, "{v}");
    assert_eq!(e["status"], want_status, "{v}");
    assert!(e["message"].as_str().is_some_and(|m| !m.is_empty()), "{v}");
}

fn extra_models_toml() -> String {
    r#"
[provider.p-disabled]
kind = "api-key"
base_url = "{UPSTREAM}"
dialects = ["anthropic"]
enabled = false

[provider.p-bad-url]
kind = "api-key"
base_url = "http://example.invalid"
dialects = ["anthropic"]

[[model]]
id = "m-soft"
soft_context_window = 120000
[model.facts]
reasoning = "switchable"
effort_levels = ["low", "high"]
max_output_tokens = 16000
context_window = 200000
[[model.route]]
provider = "p-rs"
upstream_model = "up-soft"

[[model]]
id = "m-plain"
[model.facts]
reasoning = "none"
max_output_tokens = 8192
context_window = 128000
[[model.route]]
provider = "p-rs"
upstream_model = "up-plain"

[[model]]
id = "m-claude-only"
[model.facts]
reasoning = "always"
effort_levels = ["low", "high"]
max_output_tokens = 64000
context_window = 200000
[[model.route]]
provider = "claude"
upstream_model = "up-claude"

[[model]]
id = "m-mixed"
[model.facts]
reasoning = "always"
effort_levels = ["low", "high"]
max_output_tokens = 48000
context_window = 256000
[[model.route]]
provider = "claude"
upstream_model = "up-claude"
[[model.route]]
provider = "p-rs"
upstream_model = "up-mixed"

[[model]]
id = "m-codex-only"
[model.facts]
reasoning = "always"
effort_levels = ["low", "high"]
max_output_tokens = 32000
context_window = 400000
[[model.route]]
provider = "codex"
upstream_model = "up-codex"

[[model]]
id = "m-disabled-only"
[model.facts]
reasoning = "none"
max_output_tokens = 4096
context_window = 64000
[[model.route]]
provider = "p-disabled"
upstream_model = "up-disabled"

[[model]]
id = "m-bad-url-only"
[model.facts]
reasoning = "none"
max_output_tokens = 4096
context_window = 64000
[[model.route]]
provider = "p-bad-url"
upstream_model = "up-bad"

[role.soft-role]
model = "m-soft"
description = "uses soft window"

[role.plain-role]
model = "m-plain"
description = "no thinking"

[role.claude-only-role]
model = "m-claude-only"
description = "needs claude login"

[role.mixed-role]
model = "m-mixed"
description = "has claude and api-key"

[role.codex-role]
model = "m-codex-only"
description = "uses codex login"

[role.disabled-role]
model = "m-disabled-only"
description = "provider disabled"

[role.bad-url-role]
model = "m-bad-url-only"
description = "clear-text remote url"

[role.pinned-claude-role]
model = "m-mixed@claude"
description = "pinned to claude login"
"#
    .to_string()
}

fn find_model<'a>(models: &'a [Value], name: &str) -> Option<&'a Value> {
    models.iter().find(|m| m["name"] == format!("models/{name}"))
}

#[test]
fn lists_usable_roles_and_custom_roles_with_limits_only() {
    let profile = Profile {
        name: "agy-test".into(),
        overrides: BTreeMap::from([("code".to_string(), "m-plain".to_string())]),
        disabled: vec!["review".into()],
        roles: BTreeMap::from([
            (
                "custom-ok".to_string(),
                CustomRole { model: "m-soft".into(), description: "custom soft role".into(), prompt: "p".into(), writes: false },
            ),
            (
                "custom-claude".to_string(),
                CustomRole { model: "m-claude-only".into(), description: "custom claude only".into(), prompt: "p".into(), writes: false },
            ),
        ]),
        ..Default::default()
    };
    let h = Harness::start_with_profile(Dialect::Anthropic, "claude-code".parse::<Agent>().unwrap(), &extra_models_toml(), Some(profile));
    let (s, hd, b) = h.get(M_QUERY);
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert!(hd["content-type"].to_str().unwrap().starts_with("application/json"));

    let v = json_of(&b);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["models"]);
    let models = v["models"].as_array().unwrap();

    // No catalog IDs appear in the list.
    for catalog_id in [MODEL, "m-soft", "m-plain", "m-claude-only", "m-mixed", "m-codex-only", "claude-opus-5-5"] {
        assert!(find_model(models, catalog_id).is_none(), "catalog id {catalog_id} leaked: {models:?}");
    }

    // Excluded roles: claude-only, pinned-to-claude, disabled provider, bad URL, profile-disabled, custom claude-only.
    for absent in ["claude-only-role", "pinned-claude-role", "disabled-role", "bad-url-role", "review", "custom-claude"] {
        assert!(find_model(models, absent).is_none(), "unusable role {absent} should be excluded: {models:?}");
    }

    // soft-role: inputTokenLimit uses soft_context_window (120000) over context_window (200000); switchable => thinking true.
    assert_eq!(
        find_model(models, "soft-role").unwrap(),
        &json!({
            "name": "models/soft-role",
            "displayName": "soft-role",
            "description": "uses soft window",
            "inputTokenLimit": 120000,
            "outputTokenLimit": 16000,
            "thinking": true,
            "supportedGenerationMethods": ["generateContent"],
        })
    );

    // plain-role: inputTokenLimit falls back to context_window (128000); reasoning none => thinking false.
    assert_eq!(
        find_model(models, "plain-role").unwrap(),
        &json!({
            "name": "models/plain-role",
            "displayName": "plain-role",
            "description": "no thinking",
            "inputTokenLimit": 128000,
            "outputTokenLimit": 8192,
            "thinking": false,
            "supportedGenerationMethods": ["generateContent"],
        })
    );

    // mixed-role: claude drops, api-key remains usable; reasoning always => thinking true.
    assert_eq!(
        find_model(models, "mixed-role").unwrap(),
        &json!({
            "name": "models/mixed-role",
            "displayName": "mixed-role",
            "description": "has claude and api-key",
            "inputTokenLimit": 256000,
            "outputTokenLimit": 48000,
            "thinking": true,
            "supportedGenerationMethods": ["generateContent"],
        })
    );

    // codex-role: codex login kind is usable (AP§6.3).
    assert_eq!(
        find_model(models, "codex-role").unwrap(),
        &json!({
            "name": "models/codex-role",
            "displayName": "codex-role",
            "description": "uses codex login",
            "inputTokenLimit": 400000,
            "outputTokenLimit": 32000,
            "thinking": true,
            "supportedGenerationMethods": ["generateContent"],
        })
    );

    // Overridden role uses override's model facts and annotated description.
    let code = find_model(models, "code").expect("code role present");
    assert_eq!(code["inputTokenLimit"], 128000);
    assert_eq!(code["outputTokenLimit"], 8192);
    assert_eq!(code["thinking"], false);
    assert!(code["description"].as_str().unwrap().contains("profile agy-test: m-plain"), "{code}");

    // Custom role with usable provider is included with its limits.
    assert_eq!(
        find_model(models, "custom-ok").unwrap(),
        &json!({
            "name": "models/custom-ok",
            "displayName": "custom-ok",
            "description": "custom soft role",
            "inputTokenLimit": 120000,
            "outputTokenLimit": 16000,
            "thinking": true,
            "supportedGenerationMethods": ["generateContent"],
        })
    );

    // Never hits upstream.
    assert!(h.upstream_paths().is_empty());
}

#[test]
fn auth_failures_return_gemini_error_form() {
    let h = Harness::start(Dialect::Anthropic, "agy".parse::<Agent>().unwrap(), "");
    let bearer = format!("Bearer {}", h.token());
    let cases = [
        vec![],
        vec![("authorization", bearer.as_str())],
        vec![("x-zygo-session", h.session_id())],
        vec![("authorization", "Bearer wrong-token"), ("x-zygo-session", h.session_id())],
        vec![("authorization", bearer.as_str()), ("x-zygo-session", "no-such-session")],
    ];
    for hd in cases {
        let (s, _, b) = h.get_as(M, &hd);
        assert_gemini_error(s, &b, 401, "UNAUTHENTICATED");
    }

    // Suspended team session also returns Gemini error form.
    let (id, token) = h.team_session();
    let team_bearer = format!("Bearer {token}");
    let who = [("authorization", team_bearer.as_str()), ("x-zygo-session", id.as_str())];
    assert_eq!(h.get_as(M, &who).0, 200);
    h.advance(Duration::from_secs(6 * 60));
    let (s, _, b) = h.get_as(M, &who);
    assert_gemini_error(s, &b, 401, "UNAUTHENTICATED");

    assert!(h.upstream_paths().is_empty());
}

#[test]
fn other_genai_paths_return_404_and_405_in_gemini_form() {
    let h = Harness::start(Dialect::Anthropic, "agy".parse::<Agent>().unwrap(), "");
    for (method, path) in [
        ("GET", "genai"),
        ("GET", "genai/v1beta/other"),
        ("POST", "genai/v1beta/models/code:generateContent"),
        ("POST", "genai/v1beta/models/code:streamGenerateContent"),
        ("POST", "genai/v1beta/models/code:countTokens"),
    ] {
        let (s, _, b) = if method == "POST" { h.post_as(path, &[], &json!({})) } else { h.get_as(path, &[]) };
        assert_gemini_error(s, &b, 404, "NOT_FOUND");
    }

    let (s, _, b) = h.post_as(M, &[], &json!({}));
    assert_gemini_error(s, &b, 405, "INVALID_ARGUMENT");

    // Prefix guard: `/genaix/...` stays in the Anthropic error shape.
    let (s, _, b) = h.get_as("genaix/v1beta/models", &[]);
    assert_eq!(s, 404);
    assert_eq!(json_of(&b)["type"], "error");
    assert_eq!(json_of(&b)["error"]["type"], "zygo_not_found");
}

#[test]
fn genai_model_reads_counts_only_gateway_user_agent_and_defaults_to_zero() {
    // Deserializing an older reply without `genai_model_reads` yields 0.
    let old: SessionStatus = serde_json::from_value(json!({
        "session": "S1",
        "profile": null,
        "work": null,
        "used_context": null,
        "effective_window": null,
        "compact": null,
        "cache_read_share": null,
        "expires_at": ""
    }))
    .unwrap();
    assert_eq!(old.genai_model_reads, 0);

    let h = Harness::start(Dialect::Anthropic, "agy".parse::<Agent>().unwrap(), "");
    let bearer = format!("Bearer {}", h.token());
    let status_path = format!("v1/zygo/sessions/{}/status", h.session_id());
    let read_count = || -> u64 {
        let (s, _, b) = h.get(&status_path);
        assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
        let st: SessionStatus = serde_json::from_slice(&b).unwrap();
        st.genai_model_reads
    };

    assert_eq!(read_count(), 0);

    // Unauthenticated request WITH auth_method=gateway does not count.
    let (s, _, _) =
        h.get_as(M, &[("authorization", "Bearer wrong"), ("x-zygo-session", h.session_id()), ("user-agent", "agy/1.6.2 (auth_method=gateway)")]);
    assert_eq!(s, 401);
    assert_eq!(read_count(), 0);

    // Authenticated request WITHOUT User-Agent does not count.
    let (s, _, _) = h.get_as(M, &[("authorization", bearer.as_str()), ("x-zygo-session", h.session_id())]);
    assert_eq!(s, 200);
    assert_eq!(read_count(), 0);

    // Authenticated request with non-gateway User-Agent does not count.
    let (s, _, _) = h.get_as(M, &[("authorization", bearer.as_str()), ("x-zygo-session", h.session_id()), ("user-agent", "curl/8.0")]);
    assert_eq!(s, 200);
    assert_eq!(read_count(), 0);

    // Authenticated requests WITH auth_method=gateway increment the counter.
    let (s, _, _) = h.get_as(
        M_QUERY,
        &[("authorization", bearer.as_str()), ("x-zygo-session", h.session_id()), ("user-agent", "antigravity/1.6.2 (auth_method=gateway)")],
    );
    assert_eq!(s, 200);
    assert_eq!(read_count(), 1);

    let (s, _, _) = h.get_as(M, &[("authorization", bearer.as_str()), ("x-zygo-session", h.session_id()), ("user-agent", "auth_method=gateway")]);
    assert_eq!(s, 200);
    assert_eq!(read_count(), 2);
}

#[test]
fn genai_error_maps_status_codes_to_google_statuses() {
    let cases = [
        (StatusCode::BAD_REQUEST, 400, "INVALID_ARGUMENT"),
        (StatusCode::UNAUTHORIZED, 401, "UNAUTHENTICATED"),
        (StatusCode::FORBIDDEN, 403, "PERMISSION_DENIED"),
        (StatusCode::NOT_FOUND, 404, "NOT_FOUND"),
        (StatusCode::TOO_MANY_REQUESTS, 429, "RESOURCE_EXHAUSTED"),
        (StatusCode::NOT_IMPLEMENTED, 501, "UNIMPLEMENTED"),
        (StatusCode::INTERNAL_SERVER_ERROR, 500, "INTERNAL"),
        (StatusCode::BAD_GATEWAY, 502, "UNAVAILABLE"),
        (StatusCode::SERVICE_UNAVAILABLE, 503, "UNAVAILABLE"),
        (StatusCode::GATEWAY_TIMEOUT, 504, "DEADLINE_EXCEEDED"),
    ];
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        for (sc, code, google_status) in cases {
            let resp = genai_error(sc, "boom");
            let status = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 16).await.unwrap();
            assert_eq!(status.as_u16(), code);
            assert_eq!(json_of(&bytes), json!({"error": {"code": code, "message": "boom", "status": google_status}}));
        }
    });
}
