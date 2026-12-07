//! AP-2: the record of premises PA1, PA2 and PA3 (auth providers design A§7, A§5.6): the Codex backend request,
//! `auth.json` and its refresh, and the model list. The record `fixtures/codex-login/result.json` comes from a
//! live run of `scripts/premises/live-codex-login.sh` on the operator's ChatGPT login (D4); these tests read the
//! record only (K-C5: no test runs `codex` or reads a login).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// The keys of the Produces line of node AP-2: each must be present with a value that is not empty.
const KEYS: [&str; 15] = [
    "codex_version",
    "date",
    "pa1.base_url",
    "pa1.path",
    "pa1.headers",
    "pa1.forced_body_fields",
    "pa1.event_names",
    "pa2.auth_json_keys",
    "pa2.expiry_source",
    "pa2.refresh_url",
    "pa2.refresh_body_keys",
    "pa2.refresh_token_rotates",
    "pa2.access_token_lifetime_s",
    "pa2.margin_s",
    "pa3.model_ids",
];

fn record_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex-login/result.json")
}

/// The text of the record at `path`; an absent or unreadable record is an error.
fn load(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The value at a dotted key, or None.
fn at<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(v, |v, k| v.get(k))
}

/// True for null, "", [] and {}.
fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn b64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

/// The number of bytes from `i` on that satisfy `f`.
fn run(t: &[u8], i: usize, f: impl Fn(u8) -> bool) -> usize {
    t[i.min(t.len())..].iter().take_while(|&&b| f(b)).count()
}

/// A JWT: `eyJ`, 10 or more base64url bytes, a dot, 10 or more base64url bytes.
fn jwt_at(t: &[u8], i: usize) -> bool {
    if !t[i..].starts_with(b"eyJ") {
        return false;
    }
    let a = run(t, i + 3, b64url);
    a >= 7 && t.get(i + 3 + a) == Some(&b'.') && run(t, i + 4 + a, b64url) >= 10
}

/// A bearer credential: `Bearer `, then 16 or more token bytes.
fn bearer_at(t: &[u8], i: usize) -> bool {
    t[i..].starts_with(b"Bearer ") && run(t, i + 7, |b| b64url(b) || b".~+/=".contains(&b)) >= 16
}

/// A ChatGPT refresh token: `rt.` at a word start, then 16 or more base64url bytes.
fn refresh_at(t: &[u8], i: usize) -> bool {
    t[i..].starts_with(b"rt.") && (i == 0 || !t[i - 1].is_ascii_alphanumeric()) && run(t, i + 3, b64url) >= 16
}

/// An account id: a UUID, 8-4-4-4-12 hex digits.
fn uuid_at(t: &[u8], i: usize) -> bool {
    let mut j = i;
    for (n, want) in [8usize, 4, 4, 4, 12].into_iter().enumerate() {
        if n > 0 {
            if t.get(j) != Some(&b'-') {
                return false;
            }
            j += 1;
        }
        if run(t, j, |b| b.is_ascii_hexdigit()) < want {
            return false;
        }
        j += want;
    }
    true
}

/// The first secret form in `text`, named.
fn secret_form(text: &str) -> Option<&'static str> {
    let t = text.as_bytes();
    (0..t.len()).find_map(|i| {
        if jwt_at(t, i) {
            Some("a bearer token (JWT)")
        } else if bearer_at(t, i) {
            Some("a bearer token")
        } else if refresh_at(t, i) {
            Some("a refresh token")
        } else if uuid_at(t, i) {
            Some("an account id (UUID)")
        } else {
            None
        }
    })
}

/// Checks the text of the AP-2 record: no secret form; JSON; each key of the Produces line present and not
/// empty; `codex_version` a dotted version; `date` YYYY-MM-DD; `pa3.model_ids` a list of model ids.
fn check(text: &str) -> Result<(), String> {
    if let Some(form) = secret_form(text) {
        return Err(format!("the record holds a value of the form of {form}"));
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if !v.is_object() {
        return Err("the record is not a JSON object".into());
    }
    for k in KEYS {
        match at(&v, k) {
            None => return Err(format!("no `{k}`")),
            Some(x) if empty(x) => return Err(format!("`{k}` is empty")),
            Some(_) => {}
        }
    }
    let ver = at(&v, "codex_version").and_then(Value::as_str).ok_or("`codex_version` is not a string")?;
    if ver.split('.').count() != 3 || !ver.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return Err(format!("`codex_version` {ver:?} is not a dotted version"));
    }
    let date = at(&v, "date").and_then(Value::as_str).ok_or("`date` is not a string")?;
    let shape = date.len() == 10 && date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !shape {
        return Err(format!("`date` {date:?} is not YYYY-MM-DD"));
    }
    let ids = at(&v, "pa3.model_ids").and_then(Value::as_array).ok_or("`pa3.model_ids` is not a list")?;
    if ids.iter().any(|m| m.as_str().is_none_or(|s| s.trim().is_empty())) {
        return Err("`pa3.model_ids` holds a value that is not a model id".into());
    }
    for k in ["pa2.access_token_lifetime_s", "pa2.margin_s"] {
        if at(&v, k).and_then(Value::as_u64).is_none() {
            return Err(format!("`{k}` is not a count of seconds"));
        }
    }
    Ok(())
}

/// A complete record with made-up values.
fn record() -> Value {
    json!({
        "codex_version": "0.173.0",
        "date": "2026-12-04",
        "pa1": {
            "base_url": "https://chatgpt.com/backend-api/codex",
            "path": "/responses",
            "headers": { "authorization": "scheme Bearer", "chatgpt-account-id": "present" },
            "forced_body_fields": { "store": false, "stream": true },
            "event_names": ["response.created", "response.completed"]
        },
        "pa2": {
            "auth_json_keys": { "auth_mode": "str", "tokens": { "access_token": "str" } },
            "expiry_source": "the exp claim of tokens.access_token",
            "refresh_url": "https://auth.openai.com/oauth/token",
            "refresh_body_keys": ["client_id", "grant_type", "refresh_token"],
            "refresh_token_rotates": true,
            "access_token_lifetime_s": 864000,
            "margin_s": 300
        },
        "pa3": { "model_ids": ["gpt-a", "gpt-b"] }
    })
}

/// Removes the dotted key from `v`.
fn remove(v: &mut Value, key: &str) {
    let (parent, last) = key.rsplit_once('.').map_or((None, key), |(p, l)| (Some(p), l));
    let obj = match parent {
        Some(p) => p.split('.').try_fold(&mut *v, |v, k| v.get_mut(k)),
        None => Some(&mut *v),
    };
    obj.and_then(Value::as_object_mut).unwrap().remove(last);
}

/// Sets the dotted key of `v` to `x`.
fn set(v: &mut Value, key: &str, x: Value) {
    *key.split('.').try_fold(&mut *v, |v, k| v.get_mut(k)).unwrap() = x;
}

#[test]
fn the_ap2_record_exists_and_is_complete() {
    let text = load(&record_path()).unwrap();
    check(&text).unwrap();
}

#[test]
fn an_absent_record_fails() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("result.json")).is_err());
}

#[test]
fn a_complete_record_passes() {
    check(&record().to_string()).unwrap();
    check(&serde_json::to_string_pretty(&record()).unwrap()).unwrap();
}

#[test]
fn each_key_of_the_produces_line_absent_or_empty_fails() {
    for k in KEYS {
        let mut v = record();
        remove(&mut v, k);
        assert!(check(&v.to_string()).is_err(), "{k} absent");
        for bad in [Value::Null, json!(""), json!(" "), json!([]), json!({})] {
            let mut v = record();
            set(&mut v, k, bad.clone());
            assert!(check(&v.to_string()).is_err(), "{k} = {bad}");
        }
    }
}

#[test]
fn an_empty_model_list_fails() {
    let mut v = record();
    set(&mut v, "pa3.model_ids", json!([]));
    assert!(check(&v.to_string()).unwrap_err().contains("pa3.model_ids"));
    for bad in [json!([""]), json!([1]), json!(["gpt-a", null]), json!("gpt-a")] {
        let mut v = record();
        set(&mut v, "pa3.model_ids", bad.clone());
        assert!(check(&v.to_string()).is_err(), "{bad}");
    }
}

/// Made-up values of each secret form, built at run time so that this file holds no literal of one.
fn secrets() -> Vec<(&'static str, String)> {
    let part = "A".repeat(24);
    vec![
        ("JWT", format!("{}{part}.{part}.{part}", ["ey", "J"].concat())),
        ("JWT without signature", format!("{}{part}.{part}", ["ey", "J"].concat())),
        ("bearer", format!("{} {part}", ["Bear", "er"].concat())),
        ("refresh token", format!("{}{part}.{part}", ["r", "t."].concat())),
        ("account id", format!("{}-{}-{}-{}-{}", "1".repeat(8), "a".repeat(4), "b".repeat(4), "c".repeat(4), "d".repeat(12))),
    ]
}

#[test]
fn a_record_with_a_secret_form_fails() {
    for (name, s) in secrets() {
        for key in ["pa1.path", "pa2.expiry_source", "pa1.headers.chatgpt-account-id"] {
            let mut v = record();
            set(&mut v, key, json!(format!("x {s} y")));
            let e = check(&v.to_string()).unwrap_err();
            assert!(e.contains("the form of"), "{name} in {key}: {e}");
        }
        let mut v = record();
        v["note"] = json!(s);
        assert!(check(&v.to_string()).is_err(), "{name} as a value");
        let mut v = record();
        v["pa3"]["model_ids"] = json!(["gpt-a", s]);
        assert!(check(&v.to_string()).is_err(), "{name} as a model id");
    }
}

#[test]
fn near_forms_are_not_secrets() {
    for text in [
        "scheme Bearer",
        "Bearer short",
        "start.abcdefghijklmnopqrstuvwxyz",
        "eyJshort.x",
        "1111-2222-3333",
        "response.output_text.delta",
        "https://auth.openai.com/oauth/token",
    ] {
        assert_eq!(secret_form(text), None, "{text}");
    }
}

#[test]
fn malformed_records_fail() {
    for text in ["", "[]", "{", "\"PA1\"", "{}"] {
        assert!(check(text).is_err(), "{text:?}");
    }
    for (k, bad) in [
        ("codex_version", json!("0.173")),
        ("codex_version", json!("v0.173.0")),
        ("codex_version", json!(173)),
        ("date", json!("2026-12-4")),
        ("date", json!("04-12-2026")),
        ("pa2.access_token_lifetime_s", json!("864000")),
        ("pa2.margin_s", json!(-1)),
    ] {
        let mut v = record();
        set(&mut v, k, bad.clone());
        assert!(check(&v.to_string()).is_err(), "{k} = {bad}");
    }
}

// AP-17: the record of the live acceptance of the auth providers program (A-G1, A§7 PA1 and PA2 "Pass", A§9; D3,
// D4). `fixtures/codex-login/live.json` comes from one run of `scripts/premises/live-auth.sh` on the operator's
// logins; the `live_` tests read the record only.

fn live_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex-login/live.json")
}

/// The provider at `g1.<role>`: a string, or the `provider` of an object.
fn served(v: &Value, role: &str) -> Option<String> {
    let x = at(v, &format!("g1.{role}"))?;
    x.as_str().or_else(|| x.get("provider").and_then(Value::as_str)).map(str::to_string)
}

/// The `result` of a premise: the string itself, or the `result` of an object.
fn outcome<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    let x = at(v, key)?;
    x.as_str().or_else(|| x.get("result").and_then(Value::as_str))
}

/// Checks the text of the AP-17 record: no secret form; JSON; the keys of the Produces line (`date`, `zygo_commit`,
/// `g1`, `pa1`, `pa2`, `config_check`); `g1` names `claude` for `lead` and `codex` for `code`; `pa1` and `pa2` pass;
/// `pa2.codex_still_logged_in` is true; `config_check.exit` is 0 and `config_check.path` names the copy.
fn check_live(text: &str) -> Result<(), String> {
    if let Some(form) = secret_form(text) {
        return Err(format!("the record holds a value of the form of {form}"));
    }
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if !v.is_object() {
        return Err("the record is not a JSON object".into());
    }
    for k in ["date", "zygo_commit", "g1", "pa1", "pa2", "config_check"] {
        match at(&v, k) {
            None => return Err(format!("no `{k}`")),
            Some(x) if empty(x) => return Err(format!("`{k}` is empty")),
            Some(_) => {}
        }
    }
    let date = at(&v, "date").and_then(Value::as_str).ok_or("`date` is not a string")?;
    let shape = date.len() == 10 && date.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
    if !shape {
        return Err(format!("`date` {date:?} is not YYYY-MM-DD"));
    }
    let commit = at(&v, "zygo_commit").and_then(Value::as_str).ok_or("`zygo_commit` is not a string")?;
    if !(7..=40).contains(&commit.len()) || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("`zygo_commit` {commit:?} is not a commit id"));
    }
    for (role, want) in [("lead", "claude"), ("code", "codex")] {
        match served(&v, role) {
            Some(p) if p == want => {}
            other => return Err(format!("`g1.{role}` is {other:?}, not {want:?}")),
        }
    }
    for k in ["pa1", "pa2"] {
        match outcome(&v, k) {
            Some("pass") => {}
            other => return Err(format!("`{k}` is {other:?}, not \"pass\"")),
        }
    }
    if at(&v, "pa2.codex_still_logged_in").and_then(Value::as_bool) != Some(true) {
        return Err("`pa2.codex_still_logged_in` is not true".into());
    }
    if at(&v, "config_check.exit").and_then(Value::as_i64) != Some(0) {
        return Err("`config_check.exit` is not 0".into());
    }
    if at(&v, "config_check.path").and_then(Value::as_str).is_none_or(|p| p.trim().is_empty()) {
        return Err("`config_check.path` names no copy".into());
    }
    Ok(())
}

/// A complete AP-17 record with made-up values.
fn live_record() -> Value {
    json!({
        "date": "2026-12-04",
        "zygo_commit": "f12a05d6",
        "g1": { "lead": { "provider": "claude", "status": 200 }, "code": { "provider": "codex", "status": 200 } },
        "pa1": { "result": "pass", "status": 200 },
        "pa2": { "result": "pass", "codex_still_logged_in": true, "refresh": "ok" },
        "config_check": { "exit": 0, "path": "~/scratch/config.converted.toml" }
    })
}

#[test]
fn live_the_ap17_record_exists_and_passes() {
    let text = load(&live_path()).unwrap();
    check_live(&text).unwrap();
}

#[test]
fn live_an_absent_record_fails() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("live.json")).is_err());
}

#[test]
fn live_a_complete_record_passes() {
    check_live(&live_record().to_string()).unwrap();
    let mut v = live_record();
    v["g1"] = json!({ "lead": "claude", "code": "codex" });
    v["pa1"] = json!("pass");
    check_live(&serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

#[test]
fn live_each_key_of_the_produces_line_absent_or_empty_fails() {
    for k in ["date", "zygo_commit", "g1", "pa1", "pa2", "config_check"] {
        let mut v = live_record();
        remove(&mut v, k);
        assert!(check_live(&v.to_string()).is_err(), "{k} absent");
        for bad in [Value::Null, json!(""), json!([]), json!({})] {
            let mut v = live_record();
            set(&mut v, k, bad.clone());
            assert!(check_live(&v.to_string()).is_err(), "{k} = {bad}");
        }
    }
    for (k, bad) in [("date", json!("2026-12-4")), ("zygo_commit", json!("main")), ("zygo_commit", json!("f12a"))] {
        let mut v = live_record();
        set(&mut v, k, bad.clone());
        assert!(check_live(&v.to_string()).is_err(), "{k} = {bad}");
    }
}

#[test]
fn live_g1_with_another_provider_fails() {
    for (role, bad) in [
        ("lead", json!("anthropic")),
        ("lead", json!({ "provider": "codex" })),
        ("lead", Value::Null),
        ("code", json!("claude")),
        ("code", json!({ "provider": "openai" })),
        ("code", json!({ "status": 200 })),
    ] {
        let mut v = live_record();
        v["g1"][role] = bad.clone();
        let e = check_live(&v.to_string()).unwrap_err();
        assert!(e.contains(&format!("g1.{role}")), "{role} = {bad}: {e}");
    }
    let mut v = live_record();
    remove(&mut v, "g1.code");
    assert!(check_live(&v.to_string()).unwrap_err().contains("g1.code"));
}

#[test]
fn live_pa1_or_pa2_not_pass_fails() {
    for k in ["pa1", "pa2"] {
        for bad in ["fail", "Pass", "blocked"] {
            let mut v = live_record();
            set(&mut v, &format!("{k}.result"), json!(bad));
            assert!(check_live(&v.to_string()).unwrap_err().contains(k), "{k} = {bad}");
        }
        let mut v = live_record();
        set(&mut v, k, json!("fail"));
        assert!(check_live(&v.to_string()).is_err(), "{k} = \"fail\"");
    }
    for bad in [json!(false), Value::Null, json!("true")] {
        let mut v = live_record();
        set(&mut v, "pa2.codex_still_logged_in", bad.clone());
        assert!(check_live(&v.to_string()).unwrap_err().contains("codex_still_logged_in"), "{bad}");
    }
    let mut v = live_record();
    remove(&mut v, "pa2.codex_still_logged_in");
    assert!(check_live(&v.to_string()).is_err());
}

#[test]
fn live_config_check_not_exit_0_fails() {
    for bad in [json!(1), json!(2), json!("0"), Value::Null] {
        let mut v = live_record();
        set(&mut v, "config_check.exit", bad.clone());
        assert!(check_live(&v.to_string()).unwrap_err().contains("config_check.exit"), "{bad}");
    }
    for bad in [json!(""), Value::Null] {
        let mut v = live_record();
        set(&mut v, "config_check.path", bad.clone());
        assert!(check_live(&v.to_string()).unwrap_err().contains("config_check.path"), "{bad}");
    }
}

#[test]
fn live_a_record_with_a_secret_form_fails() {
    for (name, s) in secrets() {
        for key in ["pa1.status", "pa2.refresh", "config_check.path", "g1.lead.status"] {
            let mut v = live_record();
            set(&mut v, key, json!(format!("x {s} y")));
            let e = check_live(&v.to_string()).unwrap_err();
            assert!(e.contains("the form of"), "{name} in {key}: {e}");
        }
    }
}

/// Not a check: the refresh step of `scripts/premises/live-auth.sh` (AP-17, PA2 "Pass"). It runs only with
/// `--ignored` and `ZYGO_AP17_CODEX_HOME` set: it renews the login of that account once with `codex::refresh`, the
/// clock injected at the token's expiry less `codex::MARGIN` (the margin of PA2), and writes to `ZYGO_AP17_OUT`
/// what changed, with no token value. Without the variable it does nothing.
#[test]
#[ignore = "run by scripts/premises/live-auth.sh only; it renews a real login"]
fn ap17_refresh_step() {
    use std::time::{SystemTime, UNIX_EPOCH};
    use zygo_proxy::kind::codex;
    let (Some(dir), Some(out)) = (std::env::var_os("ZYGO_AP17_CODEX_HOME"), std::env::var_os("ZYGO_AP17_OUT")) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let tokens = |d: &Path| -> Option<Value> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(d.join("auth.json")).ok()?).ok()?;
        v.get("tokens").cloned()
    };
    let keys = |d: &Path| -> Vec<String> {
        std::fs::read_to_string(d.join("auth.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().map(|o| o.keys().cloned().collect()))
            .unwrap_or_default()
    };
    let secs = |t: SystemTime| t.duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let before = codex::read_login(&dir).expect("no login in ZYGO_AP17_CODEX_HOME");
    let (t0, k0) = (tokens(&dir).unwrap_or(Value::Null), keys(&dir));
    let now = before.expires() - codex::MARGIN;
    let real = SystemTime::now();
    let url = zygo_proxy::Url::parse(codex::REFRESH_URL).unwrap();
    let changed = |t1: &Value, k: &str| t0.get(k).and_then(Value::as_str) != t1.get(k).and_then(Value::as_str);
    let r = match codex::refresh(&dir, &url, now) {
        Ok(after) => {
            let t1 = tokens(&dir).unwrap_or(Value::Null);
            json!({
                "result": "ok",
                "injected_clock_ahead_s": secs(now) - secs(real),
                "old_expires_in_s": secs(before.expires()) - secs(real),
                "new_expires_in_s": secs(after.expires()) - secs(real),
                "access_token_changed": changed(&t1, "access_token"),
                "id_token_changed": changed(&t1, "id_token"),
                "refresh_token_rotated": changed(&t1, "refresh_token"),
                "account_id_kept": !changed(&t1, "account_id"),
                "top_keys_kept": k0 == keys(&dir),
            })
        }
        Err(e) => json!({ "result": "fail", "code": e.code(), "status": e.status() }),
    };
    std::fs::write(out, format!("{r:#}\n")).unwrap();
}

// QH-2: premise PQ2 of the quota HUD design (Q§7): the facts of the Codex `x-codex-primary-*` and
// `x-codex-secondary-*` rate-limit headers. The record `fixtures/codex-login/pq2-rate-limits.json` comes from a live
// run of `scripts/premises/live-quota-codex.sh`; these tests read the record only.

const PQ2_TOP: [&str; 5] = ["codex_version", "date", "primary", "secondary", "seven_day_window"];
const PQ2_TOP_ALLOWED: [&str; 8] = ["codex_version", "date", "primary", "secondary", "seven_day_window", "through_proxy", "live_gauge", "result"];
const PQ2_TYPED: [&str; 3] = ["used_percent", "reset_at", "reset_after_seconds"];

fn pq2_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/codex-login/pq2-rate-limits.json")
}

/// The PQ2 record at `text` as JSON, after the secret-form scan.
fn pq2_parse(text: &str) -> Result<Value, String> {
    if let Some(form) = secret_form(text) {
        return Err(format!("the record holds a value of the form of {form}"));
    }
    serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))
}

/// Each key of the Produces line of node QH-2 is present; no key outside the allowed ones; the value types.
fn pq2_check_keys(v: &Value) -> Result<(), String> {
    let o = v.as_object().ok_or("the record is not a JSON object")?;
    for k in PQ2_TOP.iter().chain(["result"].iter()) {
        if !o.contains_key(*k) {
            return Err(format!("no `{k}`"));
        }
    }
    if let Some(k) = o.keys().find(|k| !PQ2_TOP_ALLOWED.contains(&k.as_str())) {
        return Err(format!("unexpected key `{k}`"));
    }
    for w in ["primary", "secondary"] {
        for k in PQ2_TYPED {
            for f in ["header_form", "parsed_type", "min", "max"] {
                if at(v, &format!("{w}.{k}.{f}")).is_none() {
                    return Err(format!("no `{w}.{k}.{f}`"));
                }
            }
        }
        if at(v, &format!("{w}.window_minutes")).is_none() {
            return Err(format!("no `{w}.window_minutes`"));
        }
    }
    if !matches!(v["seven_day_window"].as_str(), Some("primary" | "secondary" | "none")) {
        return Err("`seven_day_window` is not primary, secondary or none".into());
    }
    if !matches!(v["result"].as_str(), Some("facts recorded" | "pass" | "fail")) {
        return Err("`result` is not `facts recorded`, `pass` or `fail`".into());
    }
    Ok(())
}

/// `window_minutes` of both windows are integers.
fn pq2_check_windows(v: &Value) -> Result<(), String> {
    for w in ["primary", "secondary"] {
        let m = at(v, &format!("{w}.window_minutes")).ok_or_else(|| format!("no `{w}.window_minutes`"))?;
        if !(m.is_i64() || m.is_u64()) {
            return Err(format!("`{w}.window_minutes` is not an integer"));
        }
    }
    Ok(())
}

/// With `facts recorded`: the seven-day window has 10080 minutes, `used_percent` parses to 0..=100, `reset_at` to an
/// integer.
fn pq2_check_seven_day(v: &Value) -> Result<(), String> {
    if !matches!(v["result"].as_str(), Some("facts recorded" | "pass")) {
        return Ok(());
    }
    let w = v["seven_day_window"].as_str().filter(|w| *w != "none").ok_or("`facts recorded` with no seven-day window")?;
    if at(v, &format!("{w}.window_minutes")).and_then(Value::as_i64) != Some(10080) {
        return Err(format!("`{w}.window_minutes` is not 10080"));
    }
    let p = at(v, &format!("{w}.used_percent")).ok_or("no used_percent")?;
    if !matches!(p["parsed_type"].as_str(), Some("integer" | "number")) {
        return Err("`used_percent` does not parse to a number".into());
    }
    let (lo, hi) = (p["min"].as_f64(), p["max"].as_f64());
    if !(lo.is_some_and(|x| x >= 0.0) && hi.is_some_and(|x| x <= 100.0) && lo <= hi) {
        return Err("`used_percent` range is not within 0 to 100".into());
    }
    if at(v, &format!("{w}.reset_at.parsed_type")) != Some(&json!("integer")) {
        return Err("`reset_at` does not parse to an integer".into());
    }
    Ok(())
}

/// A complete record with made-up values.
fn pq2_sample() -> Value {
    let typed = |max: i64| {
        json!({
            "used_percent": { "header_form": "decimal number", "parsed_type": "number", "min": 0, "max": 100 },
            "reset_at": { "header_form": "unix seconds", "parsed_type": "integer", "min": 1, "max": max },
            "reset_after_seconds": { "header_form": "seconds", "parsed_type": "integer", "min": 0, "max": 604_800 }
        })
    };
    let mut p = typed(2);
    let mut s = typed(3);
    p["window_minutes"] = json!(300);
    s["window_minutes"] = json!(10080);
    json!({ "codex_version": "0.173.0", "date": "2026-12-06", "primary": p, "secondary": s, "seven_day_window": "secondary", "result": "facts recorded" })
}

fn pq2_record() -> Value {
    pq2_parse(&load(&pq2_path()).expect("the PQ2 record exists")).expect("the PQ2 record parses")
}

#[test]
fn pq2_record_exists_with_each_key_of_the_produces_line() {
    pq2_check_keys(&pq2_record()).unwrap();
    assert!(pq2_check_keys(&pq2_sample()).is_ok());
    for k in PQ2_TOP.iter().chain(["result"].iter()) {
        let mut v = pq2_sample();
        v.as_object_mut().unwrap().remove(*k);
        assert!(pq2_check_keys(&v).is_err(), "{k}");
    }
    let mut v = pq2_sample();
    remove(&mut v, "secondary.reset_at.parsed_type");
    assert!(pq2_check_keys(&v).is_err());
    let mut v = pq2_sample();
    v["extra"] = json!(1);
    assert!(pq2_check_keys(&v).is_err());
}

#[test]
fn pq2_window_minutes_are_integers() {
    pq2_check_windows(&pq2_record()).unwrap();
    for bad in [json!("300"), json!(300.5), json!(null)] {
        let mut v = pq2_sample();
        set(&mut v, "primary.window_minutes", bad);
        assert!(pq2_check_windows(&v).is_err());
    }
}

#[test]
fn pq2_seven_day_window_has_10080_minutes_and_typed_values() {
    pq2_check_seven_day(&pq2_record()).unwrap();
    assert!(pq2_check_seven_day(&pq2_sample()).is_ok());
    let mut v = pq2_sample();
    set(&mut v, "secondary.window_minutes", json!(300));
    assert!(pq2_check_seven_day(&v).is_err());
    let mut v = pq2_sample();
    set(&mut v, "seven_day_window", json!("none"));
    assert!(pq2_check_seven_day(&v).is_err());
    let mut v = pq2_sample();
    set(&mut v, "secondary.used_percent.max", json!(150));
    assert!(pq2_check_seven_day(&v).is_err());
    let mut v = pq2_sample();
    set(&mut v, "secondary.reset_at.parsed_type", json!("string"));
    assert!(pq2_check_seven_day(&v).is_err());
    let mut v = pq2_sample();
    set(&mut v, "result", json!("fail"));
    set(&mut v, "seven_day_window", json!("none"));
    assert!(pq2_check_seven_day(&v).is_ok());
}

#[test]
fn pq2_record_holds_no_token_and_no_account_id() {
    let text = load(&pq2_path()).unwrap();
    assert_eq!(secret_form(&text), None);
    let lower = text.to_ascii_lowercase();
    assert!(!lower.contains("bearer") && !lower.contains("refresh_token") && !lower.contains("account_id"), "{text}");
    for (what, secret) in [
        ("jwt", "eyJhbGciOiJub25lIn0.eyJleHAiOjF9AAAA"),
        ("bearer", "Bearer abcdefghijklmnop12345678"),
        ("refresh", "rt.abcdefghijklmnop12345678"),
        ("uuid", "0123abcd-0123-abcd-0123-0123456789ab"),
    ] {
        let mut v = pq2_sample();
        v["note"] = json!(secret);
        assert!(pq2_parse(&v.to_string()).is_err(), "{what}");
    }
}

// QH-9: the live acceptance of PQ2 "through the zygo proxy": the record holds `through_proxy` and `live_gauge`
// (booleans); a `verified` row of `docs/premises.md` needs both true.

/// The result column of the row `id` in `docs/premises.md`.
fn premises_row_result(text: &str, id: &str) -> Result<String, String> {
    let line = text.lines().find(|l| l.starts_with(&format!("| {id} |"))).ok_or_else(|| format!("no row {id}"))?;
    line.split('|').nth(6).map(|c| c.trim().to_string()).ok_or_else(|| format!("row {id} has no result column"))
}

/// `through_proxy` and `live_gauge` are booleans; with the row `verified` both are true.
fn pq2_check_live(v: &Value, row_result: &str) -> Result<(), String> {
    for k in ["through_proxy", "live_gauge"] {
        let b = v.get(k).ok_or_else(|| format!("no `{k}`"))?.as_bool().ok_or_else(|| format!("`{k}` is not a boolean"))?;
        if !b && row_result == "verified" {
            return Err(format!("`{k}` is false while the row says verified"));
        }
    }
    Ok(())
}

fn pq2_row_result() -> String {
    let text = load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/premises.md")).expect("docs/premises.md");
    premises_row_result(&text, "PQ2").unwrap()
}

#[test]
fn pq2_through_proxy_and_live_gauge_are_in_the_record() {
    pq2_check_live(&pq2_record(), &pq2_row_result()).unwrap();
    let mut v = pq2_sample();
    assert!(pq2_check_live(&v, "facts recorded").is_err(), "absent keys");
    v["through_proxy"] = json!(true);
    assert!(pq2_check_live(&v, "facts recorded").is_err(), "live_gauge absent");
    v["live_gauge"] = json!("true");
    assert!(pq2_check_live(&v, "facts recorded").is_err(), "not a boolean");
    v["live_gauge"] = json!(true);
    assert!(pq2_check_live(&v, "verified").is_ok());
}

#[test]
fn pq2_through_proxy_false_is_not_verified() {
    let mut v = pq2_sample();
    v["through_proxy"] = json!(true);
    v["live_gauge"] = json!(false);
    assert!(pq2_check_live(&v, "verified").is_err());
    assert!(pq2_check_live(&v, "failed").is_ok());
    v["live_gauge"] = json!(true);
    v["through_proxy"] = json!(false);
    assert!(pq2_check_live(&v, "verified").is_err());
    assert!(pq2_check_live(&v, "failed").is_ok());
}

#[test]
fn pq2_through_proxy_row_and_record_agree_on_the_result() {
    let row = pq2_row_result();
    let rec = pq2_record();
    let want = match row.as_str() {
        "verified" => "pass",
        "failed" => "fail",
        other => panic!("PQ2 row result is {other}"),
    };
    assert_eq!(rec["result"], json!(want));
    assert!(premises_row_result("| PQ2 | a | b | 1 | d | verified | e |", "PQ2").unwrap() == "verified");
    assert!(premises_row_result("| PQ1 | a |", "PQ2").is_err());
}
