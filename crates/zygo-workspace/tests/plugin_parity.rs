//! Parity guard between `crates/zygo-workspace` and `plugins/zygo-workspace` (1.0 Option A).
//!
//! Ensures critical bug fixes and schema fields stay aligned between the core crate and the WASM plugin copy
//! until single-crate consolidation in 1.1.

use std::path::Path;

fn read_repo_file(rel: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("failed to read {rel}: {e}"))
}

#[test]
fn statusline_program_field_is_present_in_both_workspace_crates() {
    for rel in [
        "crates/zygo-workspace/src/loadout.rs",
        "plugins/zygo-workspace/src/loadout.rs",
        "crates/zygo-workspace/src/state.rs",
        "plugins/zygo-workspace/src/state.rs",
        "crates/zygo-workspace/src/up.rs",
        "plugins/zygo-workspace/src/up.rs",
    ] {
        let text = read_repo_file(rel);
        assert!(text.contains("statusline_program"), "{rel} is missing `statusline_program` parity");
    }
}

#[test]
fn repo_cwd_symlink_confinement_and_direct_name_clash_are_in_both_up_files() {
    for rel in ["crates/zygo-workspace/src/up.rs", "plugins/zygo-workspace/src/up.rs"] {
        let text = read_repo_file(rel);
        assert!(text.contains("fn repo_cwd_escaped"), "{rel} is missing `repo_cwd_escaped`");
        assert!(text.contains("direct_name_clash"), "{rel} is missing `direct_name_clash`");
    }
}

#[test]
fn learn_capture_field_is_present_in_both_workspace_crates() {
    for rel in [
        "crates/zygo-workspace/src/loadout.rs",
        "plugins/zygo-workspace/src/loadout.rs",
        "crates/zygo-workspace/src/state.rs",
        "plugins/zygo-workspace/src/state.rs",
        "crates/zygo-workspace/src/up.rs",
        "plugins/zygo-workspace/src/up.rs",
        "plugins/zygo-workspace/src/zc/mod.rs",
        "plugins/zygo-workspace/src/zc/repo_def/shape.rs",
        "plugins/zygo-workspace/src/zc/repo_def/loadout.rs",
        "plugins/zygo-workspace/src/zc/repo_def/apply.rs",
    ] {
        let text = read_repo_file(rel);
        assert!(text.contains("learn_capture"), "{rel} is missing `learn_capture` parity");
    }
}

#[test]
fn grouped_session_operations_are_in_both_workspace_crates() {
    for root in ["crates/zygo-workspace/src", "plugins/zygo-workspace/src"] {
        for (file, needle) in [
            ("mux/mod.rs", "fn kill_session_group"),
            ("mux/mod.rs", "fn group_views"),
            ("mux/mod.rs", "fn attach_grouped"),
            ("mux/mod.rs", "pub fn grouped_view_name"),
            ("mux/tmux.rs", "fn group_of"),
            ("mux/tmux.rs", r#"&exact_view, "--", "destroy-unattached", "off""#),
            ("down.rs", r##""#{session_name}|#{session_group}""##),
            ("repair.rs", "fn owned_views"),
            ("up.rs", "kill_owned_views(&mux6, &session, &id)"),
            ("down.rs", "kill_session_group(&ws.tmux_session)"),
            ("repair.rs", "kill_session_group(&ws.tmux_session)"),
            ("admin.rs", "#{session_group_attached}"),
            ("mux/tmux.rs", r#""detach-on-destroy", "on""#),
            ("mux/tmux.rs", r#""show-hooks""#),
            ("state.rs", "fn set_aside"),
            ("state.rs", "fn restore_aside"),
            ("up.rs", "fn add_aside"),
            ("enlist.rs", "fn name_candidates"),
            ("enlist.rs", "fn next_name"),
            ("state.rs", "name_next"),
        ] {
            let rel = format!("{root}/{file}");
            assert!(read_repo_file(&rel).contains(needle), "{rel} is missing `{needle}`");
        }
    }
}
