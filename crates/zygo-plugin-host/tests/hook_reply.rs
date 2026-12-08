//! The reply of a plugin hook keeps the client-contract keys and passes the scrub of module text (PH§6.3, PH§6.16).

use serde_json::{json, Value};
use zygo_plugin_host::hook_reply::{contract_keys, object};

fn map(v: Value) -> serde_json::Map<String, Value> {
    let Value::Object(m) = v else { panic!("not an object") };
    m
}

#[test]
fn a_key_outside_the_contract_is_dropped() {
    let m = contract_keys(map(json!({"decision": "block", "reason": "r", "extra": 1, "updatedInput": {"a": 1}})));
    assert_eq!(Value::Object(m), json!({"decision": "block", "reason": "r"}));
}

#[test]
fn a_control_character_in_a_nested_text_is_escaped() {
    let m = contract_keys(map(json!({"hookSpecificOutput": {"additionalContext": ["a\u{1b}[31mb"]}})));
    let text = m["hookSpecificOutput"]["additionalContext"][0].as_str().unwrap();
    assert!(!text.contains('\u{1b}'), "{text:?}");
}

#[test]
fn a_reply_that_is_not_an_object_gives_nothing() {
    for v in [json!("text"), json!([1]), json!(3), json!(true), json!({}), json!({"extra": 1})] {
        assert!(object(v.clone()).is_none(), "{v}");
    }
    assert_eq!(object(json!({"decision": "block", "x": 1})).unwrap().len(), 1);
}
