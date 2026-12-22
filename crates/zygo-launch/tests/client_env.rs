//! K§6.1.2 concern 11, K§6.1.3 `env_rows`, K-D27 (CC-9): each client's child loses the rows of the base denylist,
//! and no other. Each expected list is the output of the CC-9 parent (the code of `a06b96b2`), whose one denylist
//! applied to each child.
use std::ffi::OsString;
use std::path::PathBuf;

use zygo_config::{load_with_builtin, LoadContext, Merged};
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};
use zygo_launch::client::adapter_for;
use zygo_launch::env::{child_env, local_child_env, Env};

/// The parent rows: each name that the base denylist removes by its exact name or a provider prefix, and five that it
/// keeps.
const ROWS: [&str; 20] = [
    "PATH",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "OPENROUTER_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "ZYGO_TEAM_TOKEN",
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_BRIDGE_SESSION_ID",
    "CLAUDE_CODE_ENTRYPOINT",
    "ZYGO_WORKSPACE",
    "ZYGO_PANE",
    "GH_TOKEN",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "CLAUDE_CONFIG_DIR",
    "OPENCODE_CONFIG",
];

fn merged(t: &tempfile::TempDir) -> Merged {
    let h = t.path().join("home");
    let paths = Paths {
        config_file: h.join("config.toml"),
        cache_dir: h.join("cache"),
        data_dir: h.join("data"),
        sessions_dir: h.join("cache/sessions"),
        marketplaces_dir: h.join("cache/marketplaces"),
        plugin_store: h.join("data/plugins"),
        approvals_file: h.join("data/approvals.toml"),
        usage_db: h.join("data/usage.db"),
    };
    let mut builtin = toml::Table::try_from(zygo_config::builtin::defaults()).unwrap();
    builtin.remove("marketplace");
    load_with_builtin(&LoadContext { paths, repo: None, team: None }, builtin).unwrap()
}

fn parent() -> Env {
    Env(ROWS.iter().map(|n| (OsString::from(n), OsString::from("v"))).collect())
}

fn names(e: &Env) -> Vec<String> {
    let mut v: Vec<String> = e.0.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

#[test] // K-D27
fn each_client_child_loses_the_base_denylist_rows() {
    let t = tempfile::tempdir().unwrap();
    let m = merged(&t);
    for a in Agent::ALL {
        if a.spec().dialect.is_none() {
            continue;
        }
        let (child, removed) = child_env(&parent(), &m, a.spec(), &[]);
        assert_eq!(names(&child), ["CLAUDE_CODE_MAX_OUTPUT_TOKENS", "CLAUDE_CONFIG_DIR", "GH_TOKEN", "OPENCODE_CONFIG", "PATH"], "{a}");
        assert_eq!(
            removed,
            [
                "ANTHROPIC_API_KEY",
                "CLAUDECODE",
                "CLAUDE_CODE_BRIDGE_SESSION_ID",
                "CLAUDE_CODE_CHILD_SESSION",
                "CLAUDE_CODE_ENTRYPOINT",
                "CLAUDE_CODE_OAUTH_TOKEN",
                "CLAUDE_CODE_SESSION_ID",
                "CLAUDE_CODE_USE_BEDROCK",
                "CLAUDE_CODE_USE_FOUNDRY",
                "CLAUDE_CODE_USE_VERTEX",
                "OPENAI_API_KEY",
                "OPENROUTER_API_KEY",
                "ZYGO_PANE",
                "ZYGO_TEAM_TOKEN",
                "ZYGO_WORKSPACE",
            ],
            "{a}"
        );
        // K§6.1.3: the adapter's env_rows is the client's child environment.
        assert!(adapter_for(a, PathBuf::new()).env_rows(&parent(), &m, &[], zygo_core::Transport::Proxy) == (child, removed), "{a}");
    }
}

#[test] // K§6.1.2 concern 11
fn client_specs_hold_the_concern_11_values() {
    let creds = ["CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"];
    let c = spec("claude-code");
    assert_eq!(c.env_deny, creds);
    assert_eq!(
        c.env_markers,
        ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_BRIDGE_SESSION_ID", "CLAUDE_CODE_ENTRYPOINT"]
    );
    assert_eq!(
        c.env_set,
        [
            "ANTHROPIC_BASE_URL",
            "ANTHROPIC_CUSTOM_HEADERS",
            "ANTHROPIC_MODEL",
            "ANTHROPIC_DEFAULT_FABLE_MODEL",
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "CLAUDE_CODE_SUBAGENT_MODEL",
            "CLAUDE_CODE_GATEWAY_HINT_HEADERS",
            "CLAUDE_CODE_DISABLE_AGENT_VIEW",
            "DISABLE_LOGIN_COMMAND",
            "DISABLE_LOGOUT_COMMAND",
        ]
    );
    let o = spec("opencode");
    assert_eq!(o.env_deny, creds);
    assert!(o.env_markers.is_empty());
    assert_eq!(o.env_set, ["OPENCODE_CONFIG_CONTENT"]); // OC-4, V§6.1.4
}

fn env_of(rows: &[(&str, &str)]) -> Env {
    Env(rows.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect())
}

#[test]
fn local_child_env_removes_zygo_gateway_family_json_headers() {
    for headers in [r#"{"X-Zygo-Session":"01OLD","X-Zygo-Agent-Version":"1.6.2"}"#, r#"{"x-ZyGo-SeSsIoN": "01OLD"}"#] {
        let parent = env_of(&[
            ("PATH", "/usr/bin"),
            ("AGY_OTHER", "keep"),
            ("AGY_LLM_GATEWAY_URL", "http://127.0.0.1:9999/genai"),
            ("AGY_LLM_GATEWAY_API_KEY", "old-token"),
            ("AGY_LLM_GATEWAY_HEADERS", headers),
            ("AGY_LLM_GATEWAY_MODELS", "lead"),
            ("AGY_LLM_GATEWAY_TIER_FLASH", "code"),
        ]);
        let (child, removed) = local_child_env(&parent, &[]);
        assert_eq!(names(&child), ["AGY_OTHER", "PATH"], "{headers}");
        assert_eq!(
            removed,
            ["AGY_LLM_GATEWAY_API_KEY", "AGY_LLM_GATEWAY_HEADERS", "AGY_LLM_GATEWAY_MODELS", "AGY_LLM_GATEWAY_TIER_FLASH", "AGY_LLM_GATEWAY_URL",],
            "{headers}"
        );
    }
}

#[test]
fn local_child_env_removes_zygo_gateway_family_header_lines() {
    for headers in ["X-Zygo-Session: 01OLD", "X-Other: 1\r\nx-zygo-session: 01OLD\r\n", "X-Other: 1\nX-ZYGO-SESSION:01OLD"] {
        let parent = env_of(&[
            ("PATH", "/usr/bin"),
            ("AGY_OTHER", "keep"),
            ("AGY_LLM_GATEWAY_URL", "http://127.0.0.1:9999/genai"),
            ("AGY_LLM_GATEWAY_API_KEY", "old-token"),
            ("AGY_LLM_GATEWAY_HEADERS", headers),
        ]);
        let (child, removed) = local_child_env(&parent, &[]);
        assert_eq!(names(&child), ["AGY_OTHER", "PATH"], "{headers:?}");
        assert_eq!(removed, ["AGY_LLM_GATEWAY_API_KEY", "AGY_LLM_GATEWAY_HEADERS", "AGY_LLM_GATEWAY_URL"], "{headers:?}");
    }
}

#[test]
fn local_child_env_keeps_gateway_family_without_zygo_session() {
    for headers in [
        None,
        Some(""),
        Some(r#"{"X-Corp-Tenant":"acme"}"#),
        Some(r#"{"X-Other":"x-zygo-session"}"#),
        Some("X-Corp-Tenant: acme\nX-Other: x-zygo-session"),
    ] {
        let mut rows =
            vec![("PATH", "/usr/bin"), ("AGY_LLM_GATEWAY_URL", "https://gateway.example.invalid"), ("AGY_LLM_GATEWAY_API_KEY", "user-key")];
        if let Some(h) = headers {
            rows.push(("AGY_LLM_GATEWAY_HEADERS", h));
        }
        let parent = env_of(&rows);
        let (child, removed) = local_child_env(&parent, &[]);
        let mut expected = vec!["AGY_LLM_GATEWAY_API_KEY", "AGY_LLM_GATEWAY_URL", "PATH"];
        if headers.is_some() {
            expected.push("AGY_LLM_GATEWAY_HEADERS");
            expected.sort();
        }
        assert_eq!(names(&child), expected, "{headers:?}");
        assert!(removed.is_empty(), "{headers:?}: {removed:?}");
    }
}

#[test]
fn agy_proxy_child_env_removes_gateway_family_and_google_key_vars() {
    let t = tempfile::tempdir().unwrap();
    let m = merged(&t);
    let agy = spec("agy");
    let parent = env_of(&[
        ("PATH", "/usr/bin"),
        ("HTTPS_PROXY", "http://corp-proxy.invalid:3128"),
        ("HTTP_PROXY", "http://corp-proxy.invalid:3128"),
        ("ALL_PROXY", "socks5://corp-proxy.invalid:1080"),
        ("AGY_LLM_GATEWAY_URL", "http://old.invalid/genai"),
        ("AGY_LLM_GATEWAY_API_KEY", "old-key"),
        ("AGY_LLM_GATEWAY_HEADERS", r#"{"X-Corp-Tenant":"acme"}"#),
        ("AGY_LLM_GATEWAY_MODELS", "gemini-2.5-pro"),
        ("AGY_LLM_GATEWAY_WIRE_PROTOCOL", "openai"),
        ("AGY_LLM_GATEWAY_EXTRA_MODELS", "foo"),
        ("GEMINI_API_KEY", "fake-gemini-key"),
        ("GOOGLE_API_KEY", "fake-google-key"),
        ("GOOGLE_GEMINI_BASE_URL", "http://old-gemini.invalid"),
        ("AGY_ADC_AUTH", "1"),
    ]);
    let set = vec![
        ("AGY_LLM_GATEWAY_URL".into(), "http://127.0.0.1:4321/genai".into()),
        ("AGY_LLM_GATEWAY_API_KEY".into(), "session-token".into()),
        ("AGY_LLM_GATEWAY_HEADERS".into(), r#"{"X-Zygo-Session":"01S"}"#.into()),
    ];
    let (child, removed) = child_env(&parent, &m, agy, &set);
    assert_eq!(child.get("AGY_LLM_GATEWAY_URL").and_then(|v| v.to_str()), Some("http://127.0.0.1:4321/genai"));
    assert_eq!(child.get("AGY_LLM_GATEWAY_API_KEY").and_then(|v| v.to_str()), Some("session-token"));
    assert_eq!(child.get("AGY_LLM_GATEWAY_HEADERS").and_then(|v| v.to_str()), Some(r#"{"X-Zygo-Session":"01S"}"#));
    assert_eq!(child.get("HTTPS_PROXY").and_then(|v| v.to_str()), Some("http://corp-proxy.invalid:3128"));
    assert_eq!(child.get("HTTP_PROXY").and_then(|v| v.to_str()), Some("http://corp-proxy.invalid:3128"));
    assert_eq!(child.get("ALL_PROXY").and_then(|v| v.to_str()), Some("socks5://corp-proxy.invalid:1080"));
    assert_eq!(
        names(&child),
        ["AGY_LLM_GATEWAY_API_KEY", "AGY_LLM_GATEWAY_HEADERS", "AGY_LLM_GATEWAY_URL", "ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY", "PATH",]
    );
    assert_eq!(
        removed,
        [
            "AGY_ADC_AUTH",
            "AGY_LLM_GATEWAY_EXTRA_MODELS",
            "AGY_LLM_GATEWAY_MODELS",
            "AGY_LLM_GATEWAY_WIRE_PROTOCOL",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_GEMINI_BASE_URL",
        ]
    );
}
