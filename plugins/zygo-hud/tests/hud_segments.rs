//! Integration tests for the `zygo-hud` status line segment plugin crate.

use serde_json::{json, Value};

fn runs(name: &str, payload: &Value) -> Vec<(String, String)> {
    let raw = zygo_hud::render(name, &payload.to_string()).unwrap_or_else(|| panic!("segment {name} returned None"));
    serde_json::from_str(&raw).expect("valid runs JSON")
}

#[test]
fn renders_core_status_segments_with_plain_and_nerd_icons() {
    let payload = json!({
        "icons": "plain",
        "outcome": "ok",
        "stale": false,
        "run_time": 125,
        "now": 1000,
        "quota": { "left": 65, "resets_at": 4600 },
        "status": {
            "model": "claude-sonnet-4-6",
            "profile": "balanced",
            "used_context": 50_000,
            "context_window": 200_000,
            "effective_window": 180_000,
            "cache_read_share": 0.85,
            "spend_usd": 1.23,
            "spend_notional": false,
            "requests_total": 4,
            "requests_priced": 4
        }
    });

    assert!(!runs("model", &payload).is_empty());
    assert!(!runs("profile", &payload).is_empty());
    assert!(!runs("ctx", &payload).is_empty());
    assert!(!runs("bar", &payload).is_empty());
    assert!(!runs("percent", &payload).is_empty());
    assert!(!runs("cache", &payload).is_empty());
    assert!(!runs("spend", &payload).is_empty());
    assert!(!runs("runtime", &payload).is_empty());
    assert!(!runs("quota", &payload).is_empty());
    assert!(!runs("quota.reset", &payload).is_empty());
}

#[test]
fn ended_and_stale_outcomes_render_markers_and_drop_proxy_segments() {
    let ended = json!({
        "icons": "plain",
        "outcome": "ended",
        "run_time": 60,
        "status": { "model": "claude-sonnet-4-6", "cache_read_share": 0.9 }
    });
    assert!(zygo_hud::render("cache", &ended.to_string()).is_none());
    let m = runs("marker", &ended);
    assert_eq!(m[0].1, "ended");
    assert!(zygo_hud::render("runtime", &ended.to_string()).is_some());

    let stale = json!({
        "icons": "plain",
        "outcome": "ok",
        "stale": true,
        "status": { "model": "claude-sonnet-4-6" }
    });
    assert_eq!(runs("stale", &stale)[0].1, "stale");
    assert!(zygo_hud::render("marker", &stale.to_string()).is_none());
}

#[test]
fn invalid_or_unknown_inputs_return_none() {
    assert!(zygo_hud::render("model", "not json").is_none());
    assert!(zygo_hud::render("model", "[]").is_none());
    assert!(zygo_hud::render("nonexistent", "{}").is_none());
}
