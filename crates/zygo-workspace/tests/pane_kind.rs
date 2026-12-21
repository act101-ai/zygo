//! K§6.1.2 (`PaneKind`), K§11 item 29, review focus 15: a pane kind of a state file reads into its kind and writes
//! back the same bytes; an unknown kind is refused as at the base. Each expected text is the output of the CC-8 parent
//! (the code of `c96f9d15`).
use std::fs;
use std::path::Path;
use std::time::Duration;

use tempfile::TempDir;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_workspace::state::{PaneKind, StateError, Store};

const ID: &str = "0123456789abcdef";

fn paths(p: &Path) -> Paths {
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

fn agent(id: &str) -> Agent {
    id.parse().unwrap()
}

/// A `workspace.json` with one pane whose `kind` is the JSON text `kind`, in the form that `Store::update` writes.
fn file(kind: &str) -> String {
    format!(
        r#"{{
  "version": 1,
  "id": "0123456789abcdef",
  "name": "app",
  "common_dir": "/srv/app/.git",
  "main_root": "/srv/app",
  "tmux_session": "zygo-app",
  "loadout": "solo",
  "phase": "up",
  "phase_since": 1700000000,
  "down_all": false,
  "windows": [
    {{
      "index": 0,
      "layout": "b25d,200x50,0,0,0",
      "width": 200,
      "height": 50,
      "active": true,
      "zoomed": false
    }}
  ],
  "panes": [
    {{
      "key": "kabcdefgh",
      "window": 0,
      "index": 0,
      "active": true,
      "cwd": "/srv/app",
      "kind": {kind}
    }}
  ],
  "members": {{}}
}}"#
    )
}

/// Writes `file(kind)`, reads it with `Store::read`, writes it back with a `Store::update` that changes nothing, and
/// gives the pane's kind as read and the file's bytes after the write.
fn round_trip(kind: &str) -> (PaneKind, String) {
    let t = TempDir::new().unwrap();
    let store = Store::open(&paths(t.path()), ID);
    fs::create_dir_all(store.dir()).unwrap();
    fs::write(store.dir().join("workspace.json"), file(kind)).unwrap();
    let read = store.read().unwrap().unwrap().panes[0].kind;
    store.update(Duration::from_secs(5), &mut |_| Ok(())).unwrap();
    (read, fs::read_to_string(store.dir().join("workspace.json")).unwrap())
}

/// The reason with which `Store::read` refuses `file(kind)`.
fn refusal(kind: &str) -> String {
    let t = TempDir::new().unwrap();
    let store = Store::open(&paths(t.path()), ID);
    fs::create_dir_all(store.dir()).unwrap();
    fs::write(store.dir().join("workspace.json"), file(kind)).unwrap();
    match store.read() {
        Err(StateError::Invalid { reason, .. }) => reason,
        other => panic!("{kind}: {other:?}"),
    }
}

#[test] // K§11 item 29
fn a_claude_code_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
    let (kind, bytes) = round_trip(r#""claude-code""#);
    assert_eq!(kind, PaneKind::Agent(agent("claude-code")));
    assert_eq!(bytes, file(r#""claude-code""#));
}

#[test] // review focus 15
fn an_opencode_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
    let (kind, bytes) = round_trip(r#""opencode""#);
    assert_eq!(kind, PaneKind::Agent(agent("opencode")));
    assert_eq!(bytes, file(r#""opencode""#));
}

#[test] // review focus 15
fn a_shell_pane_reads_into_its_kind_and_writes_back_the_same_bytes() {
    let (kind, bytes) = round_trip(r#""shell""#);
    assert_eq!(kind, PaneKind::Shell);
    assert_eq!(bytes, file(r#""shell""#));
    // The one-key map form reads as at the base and is written back as the string.
    let (kind, bytes) = round_trip(r#"{"opencode": null}"#);
    assert_eq!(kind, PaneKind::Agent(agent("opencode")));
    assert_eq!(bytes, file(r#""opencode""#));
}

#[test] // review focus 15: refused as at the base, with the base's reason
fn an_unknown_pane_kind_is_refused_as_at_the_base() {
    let cases = [
        (r#""codex""#, "unknown variant `codex`, expected one of `agy`, `claude-code`, `opencode`, `shell`"),
        (r#""Claude-Code""#, "unknown variant `Claude-Code`, expected one of `agy`, `claude-code`, `opencode`, `shell`"),
        (r#""""#, "unknown variant ``, expected one of `agy`, `claude-code`, `opencode`, `shell`"),
        (r#"{"codex": null}"#, "unknown variant `codex`, expected one of `agy`, `claude-code`, `opencode`, `shell`"),
        ("5", "invalid type: number, expected string or map"),
        ("null", "invalid type: null, expected string or map"),
        ("true", "invalid type: boolean `true`, expected string or map"),
        (r#"["shell"]"#, "invalid type: sequence, expected string or map"),
        (r#"{"shell": 1}"#, "invalid type: number, expected unit"),
        (r#"{"shell": null, "x": 1}"#, "invalid value: map, expected map with a single key"),
        ("{}", "invalid value: map, expected map with a single key"),
    ];
    for (kind, want) in cases {
        assert_eq!(refusal(kind), want, "{kind}");
    }
}
