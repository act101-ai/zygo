//! QH-1: premise PQ1 of the quota HUD design (Q§7): Claude Code sends `rate_limits.seven_day` in the status-line
//! payload through the zygo proxy.
//!
//! The first two tests run the hook's `collect` with the `test-hooks` seam `ZYGO_TEST_HUD_DUMP` and read the dump. The
//! others read the record `fixtures/claude-code/hud/pq1-rate-limits.json` only: they start no agent.

use std::ffi::OsString;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_hooks::statusline::data::collect;

/// One `collect` with `payload` on stdin and the dump seam set; the dump it wrote.
fn dumped(payload: &Value) -> Value {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("sessions").join("S1");
    let sd = SessionDir::new(dir.clone());
    sd.create().unwrap();
    sd.write_token("tok").unwrap();
    SessionView { session: "S1".into(), ..Default::default() }.save(&sd).unwrap();
    let (cache_dir, data_dir) = (t.path().join("cache"), t.path().join("data"));
    let paths = Paths {
        config_file: t.path().join("config.toml"),
        sessions_dir: t.path().join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    let file = t.path().join("dump.json");
    let vars = [("ZYGO_TEST_HUD_DUMP", file.to_str().unwrap().to_string()), ("ZYGO_TEST_NOW", "1800000000".to_string())];
    let env = move |key: &str| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| OsString::from(v));
    let stdin = Box::new(Cursor::new(payload.to_string().into_bytes()));
    collect(stdin, &dir, &paths, &env, Instant::now() + Duration::from_secs(8), &|_, _| false);
    serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
}

fn record_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/hud/pq1-rate-limits.json")
}

fn record() -> Value {
    let text = std::fs::read_to_string(record_path()).expect("the PQ1 record exists");
    serde_json::from_str(&text).expect("the PQ1 record is JSON")
}

#[test]
fn dump_holds_the_rate_limits_object_of_the_payload() {
    let rate_limits = json!({ "seven_day": { "used_percentage": 41.5, "resets_at": 1_800_400_000 }, "five_hour": { "used_percentage": 3, "resets_at": 1_800_010_000 } });
    let d = dumped(&json!({ "cwd": "/", "rate_limits": rate_limits }));
    assert_eq!(d["rate_limits"], rate_limits);
    assert!(d["stdin_keys"].as_array().unwrap().contains(&json!("rate_limits")));
}

#[test]
fn dump_has_no_rate_limits_key_when_the_payload_has_none() {
    let d = dumped(&json!({ "cwd": "/" }));
    assert!(d.as_object().unwrap().get("rate_limits").is_none(), "{d}");
}

#[test]
fn record_holds_each_key_of_the_contract() {
    let r = record();
    for key in ["claude_code_version", "date", "through_proxy", "seven_day", "rate_limit_header_names", "result"] {
        assert!(r.get(key).is_some(), "missing key {key}");
    }
    for key in ["used_percentage", "resets_at"] {
        let s = &r["seven_day"][key];
        for field in ["type", "min", "max"] {
            assert!(s.get(field).is_some(), "seven_day.{key}.{field} missing");
        }
    }
    assert_eq!(r["through_proxy"], json!(true));
    assert!(r["rate_limit_header_names"].as_array().unwrap().iter().all(|n| n.as_str().is_some_and(|n| n == n.to_ascii_lowercase())));
    assert!(matches!(r["result"].as_str(), Some("pass" | "fail")));
}

#[test]
fn record_types_are_number_and_integer_when_the_result_is_pass() {
    let r = record();
    if r["result"] != json!("pass") {
        return;
    }
    assert_eq!(r["seven_day"]["used_percentage"]["type"], json!("number"));
    assert_eq!(r["seven_day"]["resets_at"]["type"], json!("integer"));
}

#[test]
fn record_holds_types_and_ranges_only() {
    let r = record();
    // The ranges are the bounds of the value, not the value: 0 to 100 for the percentage, a span of at least a day for
    // the reset time.
    let p = &r["seven_day"]["used_percentage"];
    assert_eq!((p["min"].as_f64(), p["max"].as_f64()), (Some(0.0), Some(100.0)));
    let t = &r["seven_day"]["resets_at"];
    assert!(t["max"].as_i64().unwrap() - t["min"].as_i64().unwrap() >= 86_400);
    // No string of the record has the form of a token, an id (UUID) or a long opaque run.
    let mut strings = Vec::new();
    collect_strings(&r, &mut strings);
    for s in &strings {
        let lower = s.to_ascii_lowercase();
        assert!(!lower.contains("sk-ant") && !lower.contains("bearer") && !lower.contains("eyj"), "token-shaped: {s}");
        let uuid = s.len() == 36 && s.matches('-').count() == 4 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        assert!(!uuid, "id-shaped: {s}");
        let opaque = s.len() >= 24 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        assert!(!opaque, "opaque run: {s}");
    }
    // Only these keys: nothing else can carry a value.
    let keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
    for k in &keys {
        assert!(
            [
                "claude_code_version",
                "date",
                "through_proxy",
                "seven_day",
                "rate_limit_header_names",
                "result",
                "direct_session",
                "note",
                "live_gauge"
            ]
            .contains(k),
            "unexpected key {k}"
        );
    }
    let seven: Vec<&str> = r["seven_day"].as_object().unwrap().keys().map(String::as_str).collect();
    assert!(seven.iter().all(|k| ["used_percentage", "resets_at"].contains(k)), "{seven:?}");
}

fn collect_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        Value::Object(m) => m.values().for_each(|x| collect_strings(x, out)),
        _ => {}
    }
}

// QH-9: the live acceptance of the gauge. The record holds `live_gauge` (a boolean): a `claude` main role session
// showed `7d ... % left` on line 1 and no spend. The PQ1 row of `docs/premises.md` is `verified` only with it true.

fn pq1_row_result() -> String {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/premises.md")).expect("docs/premises.md");
    row_result(&text, "PQ1").unwrap()
}

fn row_result(text: &str, id: &str) -> Result<String, String> {
    let line = text.lines().find(|l| l.starts_with(&format!("| {id} |"))).ok_or_else(|| format!("no row {id}"))?;
    line.split('|').nth(6).map(|c| c.trim().to_string()).ok_or_else(|| format!("row {id} has no result column"))
}

fn check_live(r: &Value, row: &str) -> Result<(), String> {
    for key in ["through_proxy", "live_gauge"] {
        let b = r.get(key).ok_or_else(|| format!("no `{key}`"))?.as_bool().ok_or_else(|| format!("`{key}` is not a boolean"))?;
        if !b && row == "verified" {
            return Err(format!("`{key}` is false while the row says verified"));
        }
    }
    Ok(())
}

#[test]
fn record_has_live_gauge_and_the_row_agrees() {
    let r = record();
    check_live(&r, &pq1_row_result()).unwrap();
    let want = match pq1_row_result().as_str() {
        "verified" => "pass",
        "failed" => "fail",
        other => panic!("PQ1 row result is {other}"),
    };
    assert_eq!(r["result"], json!(want));
}

#[test]
fn live_gauge_absent_or_false_fails_a_verified_row() {
    let ok = json!({ "through_proxy": true, "live_gauge": true });
    assert!(check_live(&ok, "verified").is_ok());
    assert!(check_live(&json!({ "through_proxy": true }), "verified").is_err());
    assert!(check_live(&json!({ "through_proxy": true, "live_gauge": "yes" }), "failed").is_err());
    let off = json!({ "through_proxy": true, "live_gauge": false });
    assert!(check_live(&off, "verified").is_err());
    assert!(check_live(&off, "failed").is_ok());
    assert_eq!(row_result("| PQ1 | a | b | 1 | d | verified | e |", "PQ1").unwrap(), "verified");
    assert!(row_result("| PQ2 | a |", "PQ1").is_err());
}
