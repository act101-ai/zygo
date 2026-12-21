//! The reply of a plugin hook in the client contract (K§6.1.2 concern 3, PH§6.3 row "Hook", PH§6.16).

use serde_json::{Map, Value};
use zygo_core::esc_lines;

/// The keys of a hook reply in the client contract (K§6.1.2 concern 3): the top-level keys of the Claude Code hook
/// output, which the OpenCode plugin reads too, plus Antigravity's `injectSteps`. A plugin reply keeps only these
/// keys (PH§6.3 row "Hook").
pub const OUTPUT_FIELDS: &[&str] =
    &["continue", "stopReason", "suppressOutput", "systemMessage", "decision", "reason", "hookSpecificOutput", "injectSteps"];

/// `m` with only the keys of [`OUTPUT_FIELDS`], each text at any depth through `esc_lines` (PH§6.16, D6).
pub fn contract_keys(m: Map<String, Value>) -> Map<String, Value> {
    m.into_iter().filter(|(k, _)| OUTPUT_FIELDS.contains(&k.as_str())).map(|(k, v)| (k, scrub(v))).collect()
}

/// The reply `v` as a hook output object: `contract_keys` of a JSON object that keeps at least one key. A reply that
/// is no object, or that has no key left, is `None`: no reply.
pub fn object(v: Value) -> Option<Map<String, Value>> {
    match v {
        Value::Object(m) => Some(contract_keys(m)).filter(|m| !m.is_empty()),
        _ => None,
    }
}

/// Each text of `v`, at any depth, through `esc_lines` (PH§6.16, D6).
fn scrub(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(esc_lines(&s)),
        Value::Array(a) => Value::Array(a.into_iter().map(scrub).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, scrub(v))).collect()),
        other => other,
    }
}
