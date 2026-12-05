//! The doctor check `mail-twin` of the plugin (PH-23): the twin line of mail sync design S§7.5, moved with its tests
//! out of `crates/zygo/tests/mail_remote_cli.rs` (`doctor_prints_the_twin_line_*`) and `crates/zygo/tests/doctor_table.rs`
//! (`doctortable_mail_twin_lines_end_with_the_update_line`, its twin part). The update line and the client lines of
//! that check stay in the core, after the plugin's line.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zygo_workspace::doctor::{twin_lines, TWIN_LINE};
use zygo_workspace::state::Store;
use zygo_workspace::zcore::paths::Paths;

const WS_ID: &str = "0123456789abcdef";

fn paths(t: &Path) -> Paths {
    Paths {
        config_file: t.join("config.toml"),
        cache_dir: t.join("cache"),
        data_dir: t.join("data"),
        sessions_dir: t.join("cache/sessions"),
        marketplaces_dir: t.join("cache/marketplaces"),
        plugin_store: t.join("data/plugins"),
        approvals_file: t.join("data/approvals.toml"),
        usage_db: t.join("data/usage.db"),
    }
}

/// The workspace `id` with its state file, as `zygo up` writes it.
fn seed(p: &Paths, id: &str) {
    Store::open(p, id)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.common_dir = PathBuf::from("/r/.git");
            w.main_root = PathBuf::from("/r");
            w.tmux_session = "zygo-app".into();
            Ok(())
        })
        .unwrap();
}

/// `<workspaces>/<id>/mail/sync/state.json` = `v`.
fn save(p: &Paths, id: &str, v: serde_json::Value) {
    let d = p.workspaces_dir().join(id).join("mail/sync");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("state.json"), serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test] // D1: S§7.5 (rewritten)
fn twin_line_only_while_last_error_is_twin() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    seed(&p, WS_ID);
    let twins = |ws: &str| twin_lines(&p, Ok(t.path()), Some(OsStr::new(ws))).iter().filter(|l| *l == TWIN_LINE).count();
    assert_eq!(twins(WS_ID), 0); // no state.json
    save(&p, WS_ID, serde_json::json!({"last_error": "twin"}));
    assert_eq!(twins(WS_ID), 1);
    assert_eq!(twins("nothex"), 0); // no workspace: no line
    save(&p, WS_ID, serde_json::json!({"last_error": "collision"}));
    assert_eq!(twins(WS_ID), 0);
    save(&p, WS_ID, serde_json::json!({"last_ok": 1}));
    assert_eq!(twins(WS_ID), 0);
}

#[test] // S§7.5: a workspace id with no state folder gives no line; a state.json that is a link gives none
fn twin_line_needs_the_workspace_and_a_regular_file() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    save(&p, WS_ID, serde_json::json!({"last_error": "twin"}));
    assert_eq!(twin_lines(&p, Ok(t.path()), Some(OsStr::new(WS_ID))), Vec::<String>::new(), "no workspace.json");
    seed(&p, WS_ID);
    assert_eq!(twin_lines(&p, Ok(t.path()), Some(OsStr::new(WS_ID))), [TWIN_LINE]);
    #[cfg(unix)]
    {
        let s = p.workspaces_dir().join(WS_ID).join("mail/sync/state.json");
        let real = t.path().join("real.json");
        std::fs::rename(&s, &real).unwrap();
        std::os::unix::fs::symlink(&real, &s).unwrap();
        assert_eq!(twin_lines(&p, Ok(t.path()), Some(OsStr::new(WS_ID))), Vec::<String>::new(), "linked state.json");
    }
}

#[test] // D2: S§7.5 (rewritten), review F2: with no ZYGO_WORKSPACE the workspace is the checkout of the current folder
fn twin_line_for_the_checkout_of_the_current_folder() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(&t.path().join("home"));
    let repo = t.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let ok = std::process::Command::new("git").args(["init", "-q"]).current_dir(&repo).status().unwrap();
    assert!(ok.success());
    let id = zygo_workspace::identity::workspace_id(&repo.join(".git").canonicalize().unwrap());
    seed(&p, &id);
    let twins = |cwd: &Path| twin_lines(&p, Ok(cwd), None).len();
    assert_eq!(twins(&repo), 0); // no state.json
    save(&p, &id, serde_json::json!({"last_error": "twin"}));
    assert_eq!(twins(&repo), 1);
    assert_eq!(twins(t.path()), 0); // not a checkout: no workspace, no line
    let gone = std::io::Error::from(std::io::ErrorKind::NotFound);
    assert_eq!(twin_lines(&p, Err(&gone), None), Vec::<String>::new(), "no current folder: no line");
}
