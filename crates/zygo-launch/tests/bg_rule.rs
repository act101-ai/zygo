//! BG-2 (`[plugin-host:165]`, settings side): the per-session settings file of a Claude Code launch allows the mark
//! line (`zygo_hooks::bg::mark_rule`), so a rewritten Bash call keeps the permission decision of its original. Outside
//! `--yolo` zygo writes no `permissions` key but `allow`; the user's rules keep their place.

#[path = "stub_agent/harness.rs"]
mod harness;

use harness::*;
use serde_json::{json, Value};
use zygo_hooks::bg::mark_rule;

fn run_with(args: &[&str], yolo: bool) -> (Value, Rig) {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| {
        o.args = args.iter().map(|a| a.to_string()).collect();
        o.yolo = yolo;
    });
    assert_eq!(r.code, 0, "{}", r.stderr);
    (r.cap.settings, rig)
}

#[test]
fn no_yolo_writes_only_the_mark_rule() {
    let (s, rig) = run_with(&[], false);
    assert_eq!(s["permissions"], json!({ "allow": [mark_rule(&rig.zygo)] }), "{s}");
}

#[test]
fn user_permissions_keep_their_rules_and_order() {
    let user = r#"{"permissions":{"allow":["Bash(echo:*)","Read"],"deny":["Bash(rm:*)"],"defaultMode":"plan"}}"#;
    let (s, rig) = run_with(&["--settings", user], false);
    let p = &s["permissions"];
    assert_eq!(p["allow"], json!(["Bash(echo:*)", "Read", mark_rule(&rig.zygo)]), "{s}");
    assert_eq!(p["deny"], json!(["Bash(rm:*)"]), "{s}");
    assert_eq!(p["defaultMode"], json!("plan"), "{s}");
}

#[test]
fn user_allow_that_holds_the_rule_gets_it_once() {
    let rig = rig();
    let rule = mark_rule(&rig.zygo);
    let user = json!({ "permissions": { "allow": [rule.clone(), "Read"] } }).to_string();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.args = vec!["--settings".into(), user]);
    assert_eq!(r.cap.settings["permissions"]["allow"], json!([rule, "Read"]), "{}", r.cap.settings);
}

#[test]
fn user_permissions_of_the_wrong_type_leave_the_zygo_rule() {
    for user in [r#"{"permissions":"x"}"#, r#"{"permissions":{"allow":"x"}}"#] {
        let (s, rig) = run_with(&["--settings", user], false);
        assert_eq!(s["permissions"]["allow"], json!([mark_rule(&rig.zygo)]), "{user}: {s}");
    }
}

#[test]
fn yolo_keeps_deny_instead_of_prompting_and_the_mark_rule() {
    let (s, rig) = run_with(&[], true);
    assert_eq!(s["permissions"], json!({ "denyInsteadOfPrompting": true, "allow": [mark_rule(&rig.zygo)] }), "{s}");
    let user = r#"{"permissions":{"allow":["Read"],"denyInsteadOfPrompting":false}}"#;
    let (s, rig) = run_with(&["--settings", user], true);
    assert_eq!(s["permissions"]["denyInsteadOfPrompting"], json!(true), "{s}");
    assert_eq!(s["permissions"]["allow"], json!(["Read", mark_rule(&rig.zygo)]), "{s}");
}

#[test]
fn the_rule_names_the_zygo_of_the_guard_hook() {
    let (s, rig) = run_with(&[], false);
    let word = spec_quote(&rig.zygo);
    let guard = format!("{word} hook guard");
    let pre = s["hooks"]["PreToolUse"].as_array().expect("PreToolUse");
    let found = pre.iter().flat_map(|e| e["hooks"].as_array().cloned().unwrap_or_default()).any(|h| h["command"] == json!(guard));
    assert!(found, "no guard command {guard}: {s}");
    let rule = s["permissions"]["allow"][0].as_str().unwrap();
    assert_eq!(rule, mark_rule(&rig.zygo));
    // The rule escapes `\`, `(` and `)` of the prefix; with that escape undone it starts with the guard's word.
    let mut plain = String::new();
    let mut chars = rule.chars();
    while let Some(c) = chars.next() {
        plain.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
    }
    assert!(plain.starts_with(&format!("Bash({word} bg-mark")), "{rule}");
}
