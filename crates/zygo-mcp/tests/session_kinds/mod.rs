#![allow(dead_code)]
//! The nine session kinds of the `tools/list` golden files (host contract design HC§6.10) and the paths of the files.

use std::path::{Path, PathBuf};

use zygo_config::Features;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;

pub const KINDS: [&str; 9] = [
    "no-session",
    "plain",
    "member",
    "direct",
    "member-no-results",
    "member-no-work_units",
    "member-no-compact_tool",
    "member-no-workspace_tool",
    "member-no-mail",
];

pub struct Session {
    pub paths: Paths,
    pub features: Features,
    pub session_dir: Option<SessionDir>,
}

/// Sets the process environment that the tools of a session of [`make`] read: `HOME` is `root` and `ZYGO_CONFIG` is
/// `root/config.toml`, the config file that `make` writes for the same `root`. `mail::tools` loads the config of
/// `Paths::from_env()` and not that of the `McpCtx` (crates/zygo-mcp/src/tools/mail.rs:51-54).
///
/// A test target calls this one time, from one test, before that test builds a kind. The variables are not restored.
/// Thus `root` must be a directory that lives until the process ends (for example a leaked `TempDir`), so that no
/// later code of the process sees a `HOME` that is gone.
pub fn set_env(root: &Path) {
    // SAFETY: a write of the environment is sound only when no other thread reads or writes it without the lock of
    // `std::env` at the same time. The target calls this one time, from one test. The other tests of the target read
    // the environment only through `std::env`, which takes that lock, and they read none of the variables set here.
    // A later test of the target that reads `HOME` or `ZYGO_CONFIG` must not run beside the test that calls this.
    // The variables are not restored: `HOME` stays a directory that lives for the whole test and until the process
    // ends.
    unsafe {
        std::env::set_var("HOME", root);
        std::env::set_var("ZYGO_CONFIG", root.join("config.toml"));
    }
}

/// The session of `kind` under `root`: the config file and, for a kind with a session, the session directory with its
/// `view.json`. A key has the same value in the config and in the view.
///
/// The mail tools read the process environment and not the `Session`: `zygo_mcp::tools::build` lists them only when
/// `HOME` and `ZYGO_CONFIG` give a config that loads, and it must be the config of this `root`. [`set_env`] sets the
/// two variables. A target calls `set_env` one time, from one test, before that test builds a kind with `make`;
/// without it a member kind gets the mail tools of the config of the machine, or none.
pub fn make(kind: &str, agent: Agent, root: &Path) -> Session {
    if !KINDS.contains(&kind) {
        panic!("unknown session kind {kind}");
    }
    let default_config = kind == "no-session" || kind == "plain";
    let mut features = if default_config { Features::default() } else { Features { workspace_tool: true, ..Features::default() } };
    match kind {
        "member-no-results" => features.results = false,
        "member-no-work_units" => features.work_units = false,
        "member-no-compact_tool" => features.compact_tool = false,
        "member-no-workspace_tool" => features.workspace_tool = false,
        "member-no-mail" => features.mail = false,
        _ => {}
    }
    let paths = Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    };
    let config = if default_config {
        String::new()
    } else {
        format!(
            "[features]\nresults = {}\nwork_units = {}\ncompact_tool = {}\nworkspace_tool = {}\nmail = {}\n",
            features.results, features.work_units, features.compact_tool, features.workspace_tool, features.mail
        )
    };
    std::fs::write(&paths.config_file, config).unwrap();
    // The plugin tools of `tools::build` open their own sessions over `Paths::from_env()` (`HOME`, set by `set_env`):
    // they load the precompiled files of the default set from there, and compile each plugin when the folder has none
    // (about 8 s in a debug build). Only a `HOME` under `root` is written.
    let home = Paths::from_env();
    if home.cache_dir.starts_with(root) {
        zygo_plugins::testing::seed_plugin_cache(&home).unwrap();
    }
    let session = root.join("session");
    if session.exists() {
        std::fs::remove_dir_all(&session).unwrap();
    }
    let session_dir = if kind == "no-session" {
        None
    } else {
        let dir = SessionDir::new(session);
        dir.create().unwrap();
        let workspace = if kind == "plain" {
            None
        } else {
            Some(ViewWorkspace {
                member: Member { ws_id: "0123456789abcdef".into(), pane: "kabcdefgh".into(), direct: kind == "direct", ..Default::default() },
                ..Default::default()
            })
        };
        SessionView {
            session: "s".into(),
            agent,
            main_role: "lead".into(),
            results: features.results,
            work_units: features.work_units,
            compact_tool: features.compact_tool,
            mail: features.mail,
            workspace,
            ..Default::default()
        }
        .save(&dir)
        .unwrap();
        Some(dir)
    };
    Session { paths, features, session_dir }
}

pub fn golden_path(agent: Agent, kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/tools_list").join(agent.as_str()).join(format!("{kind}.json"))
}

/// The tool names of the stored golden, in its order.
pub fn golden_names(agent: Agent, kind: &str) -> Vec<String> {
    let text = std::fs::read_to_string(golden_path(agent, kind)).expect("the golden file");
    let v: serde_json::Value = serde_json::from_str(&text).expect("the golden is JSON");
    v["tools"].as_array().expect("tools is an array").iter().map(|t| t["name"].as_str().expect("a tool name").to_string()).collect()
}
