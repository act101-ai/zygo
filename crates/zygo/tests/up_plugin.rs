//! PH-23: `zygo up` is the verb `up` of the plugin `zygo-workspace`; the core keeps its command line, the OP5 check, the
//! update check, the team read and the D3 refusal of a user config that does not load (exit 11), which comes before
//! the plugin is loaded: the plugins of a call outside a session are selected from that same config.
#![cfg(unix)]

mod common;

use std::process::{Command, Stdio};

#[test] // D3: a user config that does not load ends `zygo up` with its one line and exit 11, as before the move
fn up_with_a_user_config_that_does_not_load_is_exit_11() {
    let home = tempfile::TempDir::new().unwrap();
    std::fs::write(home.path().join("config.toml"), "[limits\n").unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    common::scratch_home(&mut cmd, home.path());
    let o = cmd
        .args(["up", "--no-attach"])
        .env("PATH", home.path().join("bin"))
        .env("ZYGO_NO_UPDATE_CHECK", "1")
        .env_remove("ZYGO_SESSION_DIR")
        .env_remove("ZYGO_SESSION")
        .env_remove("TMUX")
        .current_dir(home.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(11), "{err}");
    assert!(err.starts_with("zygo up: user config ") && err.lines().count() == 1, "{err:?}");
    assert_eq!(String::from_utf8_lossy(&o.stdout), "");
}
