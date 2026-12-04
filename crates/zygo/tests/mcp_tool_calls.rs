//! `zygo mcp` writes its `tool_calls` rows in the usage database of the home (`Paths::from_env().usage_db`), with the
//! session id of the read-back write (HC-11; HC§6.9). No test measures elapsed time (item 26).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::Connection;
use zygo_core::{session_dir::SessionDir, session_view::SessionView};

mod common;

const INPUT: &str = concat!(
    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\"}}\n",
    "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
    "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"compact\",\"arguments\":{}}}\n",
);

/// The usage database of the scratch home `home` (see `Paths::from_env`).
fn usage_db(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("zygo").join("usage.db")
    } else {
        home.join(".local/share/zygo/usage.db")
    }
}

/// Runs `zygo mcp --agent claude-code` with the scratch home `home`; every `ZYGO_*` and `XDG_*` variable of the test
/// process is removed, so no real session, config or cache is named. Gives the exit code, stdout and stderr.
fn run_mcp(home: &Path, session_dir: Option<&Path>) -> (Option<i32>, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zygo"));
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|k| k.starts_with("ZYGO_") || k.starts_with("XDG_")) {
            cmd.env_remove(k);
        }
    }
    common::default_set_home(&mut cmd, home);
    for (k, d) in [("XDG_CONFIG_HOME", "xdg-config"), ("XDG_DATA_HOME", "xdg-data"), ("XDG_CACHE_HOME", "xdg-cache")] {
        cmd.env(k, home.join(d));
    }
    cmd.args(["mcp", "--agent", "claude-code"]).current_dir(home);
    if let Some(sd) = session_dir {
        cmd.env("ZYGO_SESSION_DIR", sd);
    }
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    common::write_stdin(child.stdin.take().unwrap(), INPUT.as_bytes());
    let out = child.wait_with_output().unwrap();
    (out.status.code(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

/// The stdout of one run is exactly the two replies of `INPUT` (ids 1 and 2), each a JSON-RPC line; no other line.
fn assert_replies(out: &str) {
    assert!(out.ends_with('\n'), "{out:?}");
    let lines: Vec<serde_json::Value> =
        out.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not a JSON-RPC line ({e}): {l:?}"))).collect();
    assert_eq!(lines.iter().map(|l| l["id"].clone()).collect::<Vec<_>>(), [1, 2], "{out}");
    assert!(lines.iter().all(|l| l["jsonrpc"] == "2.0"), "{out}");
    assert_eq!(lines[1]["result"]["content"][0]["text"], "compaction requested", "{out}");
}

type Row = (i64, String, String, String, i64, i64); // ts, session, module, tool, ok, latency_ms

fn rows(db: &Path) -> Vec<Row> {
    let c = Connection::open(db).unwrap();
    let mut st = c.prepare("SELECT ts, session, module, tool, ok, latency_ms FROM tool_calls ORDER BY rowid").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn mcp_writes_one_row_in_the_home_usage_db_and_none_without_a_session() {
    let h = tempfile::tempdir().unwrap();
    let home = h.path();
    std::fs::write(home.join("config.toml"), "").unwrap();
    let db = usage_db(home);
    std::fs::create_dir_all(db.parent().unwrap()).unwrap();
    drop(zygo_usage::Store::open(&db).unwrap()); // the full open, as the launcher does
    let sd = SessionDir::new(home.join("s"));
    sd.create().unwrap();
    SessionView { session: "S-bin".into(), ..Default::default() }.save(&sd).unwrap();

    let (code, out, err) = run_mcp(home, Some(&sd.root));
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(err, "");
    assert_replies(&out);
    let r = rows(&db);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((&r[0].1[..], &r[0].2[..], &r[0].3[..], r[0].4), ("S-bin", "compact_tool", "compact", 1));
    assert!(r[0].0 > 0, "{r:?}");
    assert!(r[0].5 >= 0, "{r:?}");

    let (code, out, err) = run_mcp(home, None);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(err, "");
    assert_replies(&out);
    assert_eq!(rows(&db).len(), 1);
}
