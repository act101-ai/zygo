//! K§6.1.2 concerns 1, 8 and 10 (CC-10): the binary-crate client sites read the registry.
use std::path::Path;

use zygo::cmd::compact::run;
use zygo::cmd::doctor::definition_lines;
use zygo::cmd::mcp::agent_required_line;
use zygo::cmd::verbs::VerbCtx;
use zygo::cmd::UsageError;
use zygo_config::repo_def::SystemGit;
use zygo_config::{load, takes_pool, LoadContext, Merged, LOADOUT_KINDS};
use zygo_core::client::LiveWindow;
use zygo_core::paths::Paths;
use zygo_core::{Agent, ClientSpec};

const OPENCODE_REFUSAL: &str = "OpenCode reads its window at start; relaunch with zygo opencode --compact <n>";

fn paths(root: &Path) -> Paths {
    Paths {
        config_file: root.join("config.toml"),
        cache_dir: root.join("cache"),
        data_dir: root.join("data"),
        sessions_dir: root.join("cache/sessions"),
        marketplaces_dir: root.join("cache/marketplaces"),
        plugin_store: root.join("data/plugins"),
        approvals_file: root.join("data/approvals.toml"),
        usage_db: root.join("data/usage.db"),
    }
}

/// Writes `root/config.toml` and loads it as the user layer.
fn merged(root: &Path, user_toml: &str) -> Merged {
    std::fs::write(root.join("config.toml"), user_toml).unwrap();
    load(&LoadContext { paths: paths(root), repo: None, team: None }).unwrap()
}

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

#[test] // K§6.1.2 concern 10
fn client_specs_hold_the_concern_10_values() {
    assert_eq!(spec("claude-code").live_window, LiveWindow::Changes);
    assert_eq!(spec("opencode").live_window, LiveWindow::Refused(OPENCODE_REFUSAL));
}

#[test] // K§6.1.2 concern 10, §10.2.4: the refusal comes first, and only for a client whose window cannot change
fn compact_refuses_by_the_descriptor() {
    let t = tempfile::tempdir().unwrap();
    let ctx = VerbCtx { slash: false, save: true, session_dir: None, paths: paths(t.path()) };
    for a in Agent::ALL {
        let e = run(&ctx, &["600k".to_string()], Some("S1"), Some(a)).unwrap_err();
        let text = &e.downcast_ref::<UsageError>().expect("a usage error").0;
        match a.spec().live_window {
            LiveWindow::Refused(r) => assert_eq!(text, r, "{a}"),
            LiveWindow::Changes => assert_eq!(text, "compact failed: compact has no --save; it lasts for this session", "{a}"),
        }
    }
}

#[test] // K§6.1.2 concern 1 (CC-1 row mcp.rs:6): `zygo mcp` with no --agent names each client id
fn mcp_names_each_client_id_when_agent_is_missing() {
    assert_eq!(agent_required_line(), "zygo mcp: --agent claude-code|opencode is required\n");
}

#[test] // R§9.5, K§6.1.2 concern 8 (CC-1 row doctor.rs:352 at b324e1dc): doctor's pool members are the panes that
// `zygo up` gives a pool directory (`up::pool_member`): each pool pane of a client that takes a pool, no other
fn doctor_pool_members_are_the_kinds_that_take_a_pool() {
    let t = tempfile::tempdir().unwrap();
    let (root, cwd) = (t.path().join("root"), t.path().join("cwd"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&cwd).unwrap();
    let one = root.join("one");
    std::fs::create_dir_all(one.join("a")).unwrap();
    for kind in LOADOUT_KINDS {
        let panes: String = ["x", "y"]
            .iter()
            .map(|n| format!("[[loadout.mine.window.pane]]\nkind = \"{kind}\"\nname = \"{n}\"\npool = true\n"))
            .collect();
        let user = format!("[workspace]\npool = '{}'\ndefault_loadout = \"mine\"\n[[loadout.mine.window]]\n{panes}", one.display());
        let lines = definition_lines(&cwd, &merged(&root, &user), &root.join("approvals.toml"), &root.join("cache/workspaces"), &SystemGit);
        let mut want = vec![format!("pool: {}: 1 directories", one.display())];
        if kind.parse::<Agent>().is_ok_and(|a| takes_pool(a.spec())) {
            want.push(format!("pool: {} is shared by x, y", one.join("a").display()));
        }
        assert_eq!(lines, want, "{kind}");
    }
}
