//! The route that the launch mode and the status line choose is the route that stage 5 serves under `require_zdr`
//! (PX-1; auth providers design A§5.4, A§5.8; spec §6.2, §7.5).
use std::sync::Arc;

use serde_json::json;
use zygo_config::keys::Secret;
use zygo_config::{load, KeyRef, LoadContext, Merged, Provider, ProviderFlags, ProviderKind};
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_launch::launch_mode::{decide, KeySource};
use zygo_proxy::kind::usable;
use zygo_proxy::provider::KeyResolver;
use zygo_proxy::server::StartOpts;
use zygo_proxy::session::{LaunchMode, SessionRequest};
use zygo_proxy::Proxy;

/// Every key resolves.
struct AllKeys;
impl KeyResolver for AllKeys {
    fn resolve(&self, _r: &KeyRef) -> Option<Secret> {
        Some(Secret::new("k-test"))
    }
}

/// No key resolves.
struct NoKeys;
impl KeyResolver for NoKeys {
    fn resolve(&self, _r: &KeyRef) -> Option<Secret> {
        None
    }
}

fn cc() -> Agent {
    "claude-code".parse().unwrap()
}

fn paths(p: &std::path::Path) -> Paths {
    Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    }
}

fn cfg_of(dir: &tempfile::TempDir, text: &str) -> Merged {
    std::fs::write(dir.path().join("config.toml"), text).unwrap();
    load(&LoadContext { paths: paths(dir.path()), repo: None, team: None }).unwrap()
}

/// The main role `m` on the model `zm`: the provider `za` (an `api-key` provider with a key), then `claude`. `za_zdr` and
/// `claude_zdr` set the `zdr` flag of each.
fn route_config(require_zdr: bool, za_zdr: bool, claude_zdr: bool) -> String {
    format!(
        "main_role = \"m\"\n[proxy]\nrequire_zdr = {require_zdr}\n[role.m]\nmodel = \"zm\"\n\
         [provider.za]\nkind = \"api-key\"\nbase_url = \"https://za.example.com\"\ndialects = [\"anthropic\"]\nkey = \"env:ZA_KEY\"\n\
         [provider.za.flags]\nzdr = {za_zdr}\n\
         [provider.claude]\nkind = \"claude\"\n[provider.claude.flags]\nzdr = {claude_zdr}\n\
         [[model]]\nid = \"zm\"\n\
         [[model.route]]\nprovider = \"za\"\nupstream_model = \"zm\"\n\
         [[model.route]]\nprovider = \"claude\"\nupstream_model = \"zm\"\n"
    )
}

fn modes(cfg: &Merged) -> (LaunchMode, LaunchMode) {
    (decide(cfg, None, cc(), KeySource::Local(&AllKeys), None).unwrap(), decide(cfg, None, cc(), KeySource::Server, None).unwrap())
}

#[test] // (1) a ZDR `claude` route is first usable once `require_zdr` drops the non-ZDR provider before it
fn require_zdr_picks_the_zdr_claude_route() {
    let d = tempfile::tempdir().unwrap();
    let cfg = cfg_of(&d, &route_config(true, false, true));
    assert_eq!(modes(&cfg), (LaunchMode::Login, LaunchMode::Login));
}

#[test] // (2) only non-ZDR candidates: key mode; without `require_zdr`, the first usable candidate decides as before
fn require_zdr_with_only_non_zdr_candidates_is_key_mode() {
    let d = tempfile::tempdir().unwrap();
    let cfg = cfg_of(&d, &route_config(true, false, false));
    assert_eq!(modes(&cfg), (LaunchMode::Key, LaunchMode::Key));
    let d = tempfile::tempdir().unwrap();
    let cfg = cfg_of(&d, &route_config(false, false, true));
    assert_eq!(modes(&cfg), (LaunchMode::Key, LaunchMode::Key), "za has its key and comes first");
    // No key for `za`: `claude` is the first usable candidate.
    assert_eq!(decide(&cfg, None, cc(), KeySource::Local(&NoKeys), None).unwrap(), LaunchMode::Login);
}

#[test] // (3) `usable` with `require_zdr` is false for a provider without `zdr`; otherwise it equals the call without
fn usable_applies_require_zdr() {
    let za = Provider {
        name: "za".into(),
        kind: ProviderKind::ApiKey,
        base_url: "https://za.example.com".into(),
        dialects: vec![zygo_config::Dialect::Anthropic],
        key: Some(KeyRef::Env("ZA_KEY".into())),
        enabled: true,
        ..Provider::default()
    };
    let zdr = Provider { flags: ProviderFlags { zdr: true, ..za.flags.clone() }, ..za.clone() };
    for (p, with_zdr) in [(&za, false), (&zdr, true)] {
        assert!(usable(p, &AllKeys, cc(), false));
        assert_eq!(usable(p, &AllKeys, cc(), true), with_zdr);
        assert!(!usable(p, &NoKeys, cc(), false));
        assert!(!usable(p, &NoKeys, cc(), true));
    }
}

/// A key-mode Claude Code session on a local proxy over the config `text`, with no provider key: the status and the
/// error type of a request for `model`.
fn key_mode_request(text: &str, model: &str) -> (u16, String) {
    let d = tempfile::tempdir().unwrap();
    let cfg = cfg_of(&d, text);
    let o = StartOpts { keys: Arc::new(NoKeys), ..Default::default() };
    let h = Proxy::start_local_with(Arc::new(cfg), o).unwrap();
    let g = h
        .create_session(SessionRequest {
            agent: cc(),
            agent_version: "2.1.328".into(),
            profile: None,
            mode: LaunchMode::Key,
            repo: None,
            work: None,
            pane_learn_capture: None,
            learn_capture: None,
            stored_values: vec![],
            known_plugins: Default::default(),
            plugin_set: None,
        })
        .unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (s, b) = rt.block_on(async {
        let r = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(h.url().join("anthropic/v1/messages").unwrap())
            .header("x-zygo-session", g.session.as_str())
            .header("x-api-key", g.token.as_str())
            .json(&json!({"model": model, "max_tokens": 8, "messages": [{"role": "user", "content": "hi"}]}))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.json::<serde_json::Value>().await.unwrap())
    });
    (s, b["error"]["type"].as_str().unwrap().to_string())
}

#[test] // (4) key mode, no Anthropic key: the built-in Claude model gives `zygo_provider_key_missing`
fn built_in_claude_model_without_a_key_is_key_missing() {
    assert_eq!(key_mode_request("", "claude-fable-5-2"), (503, "zygo_provider_key_missing".to_string()));
}

#[test] // (5) only an unpinned `claude` route, in key mode: `zygo_provider_unavailable`
fn only_an_unpinned_claude_route_is_unavailable() {
    let text = "[[model]]\nid = \"only-claude\"\n[[model.route]]\nprovider = \"claude\"\nupstream_model = \"only-claude\"\n";
    assert_eq!(key_mode_request(text, "only-claude"), (503, "zygo_provider_unavailable".to_string()));
}
