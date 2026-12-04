//! AP-1: the record of premise PA5 (auth providers design A§7, A§5.4): Claude Code in login mode, with
//! `ANTHROPIC_BASE_URL` set, sends the role names of `--model lead`, `/model lead` and a subagent `model = "code"`
//! unchanged as `model`. The record `fixtures/claude-code/live/pa5/result.json` comes from a live run of
//! `scripts/premises/live-login-roles.sh`; these tests read the record only (K-C5: no test runs `claude`).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Each case of the record and the role name that the run sent in it.
const CASES: [(&str, &str); 3] = [("flag_model", "lead"), ("slash_model", "lead"), ("subagent_model", "code")];

/// The token form that no record may hold, built from two parts so that this file holds no literal of it.
fn token_prefix() -> String {
    ["sk-", "ant-"].concat()
}

fn record_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/claude-code/live/pa5/result.json")
}

/// The text of the record at `path`; an absent or unreadable record is an error.
fn load(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Checks the text of a PA5 record: no token string; the keys `premise`, `claude_code_version`, `date`;
/// a `model` value in each case; and `result` = pass exactly when each case's `model` is the role name sent.
fn check(text: &str) -> Result<(), String> {
    if text.contains(&token_prefix()) {
        return Err("the record holds a string of the token form".into());
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let o = v.as_object().ok_or("the record is not a JSON object")?;
    let s = |k: &str| o.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or(format!("no `{k}` value"));
    if s("premise")? != "PA5" {
        return Err("`premise` is not PA5".into());
    }
    let ver = s("claude_code_version")?;
    if !ver.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) || ver.split('.').count() != 3 {
        return Err(format!("`claude_code_version` {ver:?} is not a dotted version"));
    }
    let date = s("date")?;
    let shape = date.len() == 10 && date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !shape {
        return Err(format!("`date` {date:?} is not YYYY-MM-DD"));
    }
    let mut all = true;
    for (case, sent) in CASES {
        let c = o.get(case).and_then(Value::as_object).ok_or(format!("no case `{case}`"))?;
        if c.get("sent").and_then(Value::as_str) != Some(sent) {
            return Err(format!("case `{case}`: `sent` is not {sent:?}"));
        }
        let model = c.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()).ok_or(format!("case `{case}` has no `model` value"))?;
        all &= model == sent;
    }
    let want = if all { "pass" } else { "fail" };
    match s("result")? {
        r if r == want => Ok(()),
        r => Err(format!("`result` is {r:?}, but the three `model` values give {want:?}")),
    }
}

/// A well-formed record with the given `model` values and `result`.
fn record(models: [&str; 3], result: &str) -> Value {
    let mut v = json!({ "premise": "PA5", "claude_code_version": "2.1.336", "date": "2026-12-03", "result": result });
    for ((case, sent), model) in CASES.into_iter().zip(models) {
        v[case] = json!({ "sent": sent, "model": model });
    }
    v
}

#[test]
fn the_pa5_record_exists_and_is_consistent() {
    let text = load(&record_path()).unwrap();
    check(&text).unwrap();
}

#[test]
fn an_absent_record_fails() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("result.json")).is_err());
}

#[test]
fn well_formed_records_pass() {
    check(&record(["lead", "lead", "code"], "pass").to_string()).unwrap();
    check(&record(["lead", "claude-opus-5-5", "code"], "fail").to_string()).unwrap();
}

#[test]
fn a_case_with_no_model_value_fails() {
    for (case, _) in CASES {
        let mut v = record(["lead", "lead", "code"], "pass");
        v[case].as_object_mut().unwrap().remove("model");
        assert!(check(&v.to_string()).unwrap_err().contains("no `model` value"), "{case}");
        v[case]["model"] = json!("");
        assert!(check(&v.to_string()).is_err(), "{case} empty");
        v[case]["model"] = Value::Null;
        assert!(check(&v.to_string()).is_err(), "{case} null");
        let mut w = record(["lead", "lead", "code"], "pass");
        w.as_object_mut().unwrap().remove(case);
        assert!(check(&w.to_string()).is_err(), "{case} absent");
    }
}

#[test]
fn a_result_that_does_not_follow_from_the_models_fails() {
    for (models, result) in [
        (["lead", "lead", "code"], "fail"),
        (["claude-opus-5-5", "lead", "code"], "pass"),
        (["lead", "claude-opus-5-5", "code"], "pass"),
        (["lead", "lead", "claude-sonnet-5"], "pass"),
        (["lead", "lead", "code"], "verified"),
    ] {
        let e = check(&record(models, result).to_string()).unwrap_err();
        assert!(e.contains("`result`"), "{models:?} {result}: {e}");
    }
}

#[test]
fn a_record_with_a_token_string_fails() {
    let mut v = record(["lead", "lead", "code"], "pass");
    v["note"] = json!(format!("{}oat01-abc", token_prefix()));
    assert!(check(&v.to_string()).unwrap_err().contains("token form"));
    let mut v = record(["lead", "lead", "code"], "pass");
    v["flag_model"]["model"] = json!(format!("{}x", token_prefix()));
    assert!(check(&v.to_string()).is_err());
}

#[test]
fn malformed_records_fail() {
    for text in ["", "[]", "{", "\"PA5\""] {
        assert!(check(text).is_err(), "{text:?}");
    }
    let mut v = record(["lead", "lead", "code"], "pass");
    v["premise"] = json!("PA1");
    assert!(check(&v.to_string()).is_err());
    for (k, bad) in [("claude_code_version", "2.1"), ("claude_code_version", ""), ("date", "2026-12-3"), ("date", "03-12-2026")] {
        let mut v = record(["lead", "lead", "code"], "pass");
        v[k] = json!(bad);
        assert!(check(&v.to_string()).is_err(), "{k} = {bad:?}");
    }
    let mut v = record(["lead", "lead", "code"], "pass");
    v["slash_model"]["sent"] = json!("code");
    assert!(check(&v.to_string()).is_err());
}
