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

/// The session of `kind` under `root`: the config file and, for a kind with a session, the session directory with its
/// `view.json`. A key has the same value in the config and in the view.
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
