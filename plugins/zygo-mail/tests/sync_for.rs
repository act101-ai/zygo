//! The mail sync gate of one workspace (mail sync design S§11, S§7.1, S-G6; E AU13): `sync_for` and
//! `sync_for_workspace`, the only copy of the gate (the core copy was removed). The cases are those that the core
//! tests held for `zygo_config::sync_for`.
use std::time::Duration;

use zygo_mail::store::Workspace;
use zygo_mail::sync::core::{sync_for, sync_for_workspace, Config, MailConfig, SyncOff, SyncSettings};

fn cfg(mail: &str) -> Config {
    Config { mail: toml::from_str::<MailConfig>(mail).unwrap() }
}

fn sync(mail: &str, ws: &str) -> Result<SyncSettings, SyncOff> {
    sync_for(&cfg(mail), ws)
}

fn on(gap: &str) -> String {
    format!("host = \"a\"\nsync_gap = \"{gap}\"\n[workspace.zygo]\nsync = \"zygo/mail\"\n")
}

#[test]
fn the_s11_example_and_the_remote_default() {
    let s11 = "host = \"studio\"\nsync_gap = \"60s\"\n\n[workspace.zygo]\nsync = \"zygo/mail\"\nremote = \"origin\"\nhost = \"studio-2\"\n";
    assert_eq!(
        sync(s11, "zygo"),
        Ok(SyncSettings { branch: "zygo/mail".into(), remote: "origin".into(), host: "studio-2".into(), sync_gap: Duration::from_secs(60) })
    );
    assert_eq!(sync(&on("60s"), "zygo").map(|s| s.remote), Ok("origin".into()));
    let up = "host = \"a\"\n[workspace.zygo]\nsync = \"zygo/mail\"\nremote = \"upstream\"\n";
    assert_eq!(sync(up, "zygo").map(|s| s.remote), Ok("upstream".into()));
}

#[test]
fn the_workspace_host_overrides_the_mail_host() {
    let user = "host = \"a\"\n[workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"b\"\n[workspace.other]\nsync = \"zygo/x\"\n";
    assert_eq!(sync(user, "zygo").map(|s| s.host), Ok("b".into()));
    assert_eq!(sync(user, "other").map(|s| s.host), Ok("a".into()));
    // a bad workspace host is not replaced by a good [mail] host
    assert_eq!(sync("host = \"a\"\n[workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"B\"\n", "zygo"), Err(SyncOff::BadHost));
    // a bad [mail] host with no workspace host
    assert_eq!(sync("host = \"-a\"\n[workspace.zygo]\nsync = \"zygo/mail\"\n", "zygo"), Err(SyncOff::BadHost));
    // a good workspace host wins over a bad [mail] host
    assert_eq!(sync("host = \"-a\"\n[workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"b\"\n", "zygo").map(|s| s.host), Ok("b".into()));
}

#[test]
fn no_sync_key_is_not_on_and_the_checks_run_in_order() {
    assert_eq!(sync("", "zygo"), Err(SyncOff::NotOn));
    assert_eq!(sync("host = \"a\"\n", "zygo"), Err(SyncOff::NotOn));
    assert_eq!(sync("host = \"a\"\n[workspace.zygo]\nremote = \"origin\"\nhost = \"b\"\n", "zygo"), Err(SyncOff::NotOn));
    // another workspace's opt-in does not turn this one on (S-G6)
    assert_eq!(sync("host = \"a\"\n[workspace.other]\nsync = \"zygo/mail\"\n", "zygo"), Err(SyncOff::NotOn));
    // order: NotOn, BadBranch, NoHost/BadHost, BadGap
    assert_eq!(sync("host = \"-a\"\nsync_gap = \"x\"\n", "zygo"), Err(SyncOff::NotOn));
    assert_eq!(sync("sync_gap = \"x\"\n[workspace.zygo]\nsync = \"main\"\n", "zygo"), Err(SyncOff::BadBranch));
    assert_eq!(sync("sync_gap = \"x\"\n[workspace.zygo]\nsync = \"zygo/mail\"\n", "zygo"), Err(SyncOff::NoHost));
    assert_eq!(sync("host = \"-a\"\nsync_gap = \"x\"\n[workspace.zygo]\nsync = \"zygo/mail\"\n", "zygo"), Err(SyncOff::BadHost));
}

#[test]
fn the_sync_gap_forms() {
    for (gap, secs) in [("0s", 0), ("60s", 60), ("5m", 300), ("2h", 7200)] {
        assert_eq!(sync(&on(gap), "zygo").map(|s| s.sync_gap), Ok(Duration::from_secs(secs)), "{gap}");
    }
    for gap in ["1d", "60", "", "1w", "-1s", "1.5m", "60S", "s"] {
        assert_eq!(sync(&on(gap), "zygo"), Err(SyncOff::BadGap), "{gap}");
    }
}

/// E AU13, S-G6: a state that a launch made does not sync until `zygo up` or `zygo mail sync` confirms it.
#[test]
fn an_enlisted_state_is_unconfirmed() {
    let mut ws = Workspace::default();
    ws.name = "app".into();
    ws.auto_enlisted = true;
    // No sync key: not on, as for every workspace.
    assert_eq!(sync_for_workspace(&Config::default(), &ws).err(), Some(SyncOff::NotOn));
    // The sync key of a workspace with this name: off until a person confirms the state.
    let on = cfg("host = \"box\"\n[workspace.app]\nsync = \"zygo/mail\"\n");
    assert_eq!(sync_for_workspace(&on, &ws).err(), Some(SyncOff::Unconfirmed));
    ws.auto_enlisted = false;
    assert!(sync_for_workspace(&on, &ws).is_ok());
}
