//! The session creation body (§7.2): `mode` is a field, `passthrough` is not, and an unknown field is refused.

use std::sync::Arc;

use serde_json::{json, Value};
use zygo_config::{load, LoadContext};
use zygo_core::ids::ulid;
use zygo_core::paths::Paths;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::TeamAuth;
use zygo_proxy::{Proxy, Url};

struct OneTeam(String);

impl TeamAuth for OneTeam {
    fn label_for(&self, token: &str) -> Option<String> {
        (token == self.0).then(|| "alpha".to_string())
    }
}

fn post(body: &Value) -> (u16, Value) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    let cfg = load(&LoadContext { paths, repo: None, team: Some(toml::from_str("").unwrap()) }).unwrap();
    let token = format!("team-{}", ulid());
    let opts = StartOpts { team: Some(Arc::new(OneTeam(token.clone()))), ..Default::default() };
    let h = Proxy::start_local_with(Arc::new(cfg), opts).unwrap();
    let url: Url = h.url().join("v1/zygo/sessions").unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let r = reqwest::Client::builder().no_proxy().build().unwrap().post(url).bearer_auth(&token).json(body).send().await.unwrap();
        let s = r.status().as_u16();
        let b = r.bytes().await.unwrap();
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    })
}

#[test]
fn a_body_with_passthrough_is_refused() {
    let (s, v) = post(
        &json!({"agent": "claude-code", "agent_version": "2.1.328", "profile": null, "mode": "key", "passthrough": false, "repo": null, "work": null}),
    );
    assert_eq!(s, 400, "{v}");
    assert_eq!(v["error"]["message"], "unknown field `passthrough`");
}

#[test]
fn a_body_with_mode_key_gets_a_session() {
    let (s, v) = post(&json!({"agent": "claude-code", "agent_version": "2.1.328", "profile": null, "mode": "key", "repo": null, "work": null}));
    assert_eq!(s, 200, "{v}");
    assert!(v["session"].is_string() && v["token"].is_string(), "{v}");
}
