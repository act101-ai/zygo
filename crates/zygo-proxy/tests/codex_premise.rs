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
