//! Integration tests for the `zygo-compact` plugin crate.

#[test]
fn compact_reply_accepts_empty_json_objects_and_rejects_extra_args() {
    for valid in ["{}", " {}", "{ }", "\n\t{}\r\n"] {
        assert_eq!(zygo_compact::reply(zygo_compact::NAME, valid), Ok(zygo_compact::REQUESTED), "input: {valid:?}");
    }
    for invalid in ["", "null", "[]", r#"{"force":true}"#, r#"{"a":1}"#, "{", "}"] {
        assert_eq!(zygo_compact::reply(zygo_compact::NAME, invalid), Err(zygo_compact::NO_ARGUMENTS.to_string()), "input: {invalid:?}");
    }
}

#[test]
fn compact_reply_rejects_unknown_tool_names() {
    assert_eq!(zygo_compact::reply("unknown", "{}"), Err("zygo-compact has no tool unknown".to_string()));
}

#[test]
fn compact_schema_forbids_additional_properties_and_hides_prices() {
    assert_eq!(zygo_compact::INPUT_SCHEMA, r#"{"type":"object","additionalProperties":false}"#);
    let lower = zygo_compact::DESCRIPTION.to_ascii_lowercase();
    for forbidden in ["window", "price", "cost", "token", "$"] {
        assert!(!lower.contains(forbidden), "description must not mention {forbidden}");
    }
}
