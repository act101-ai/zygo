//! The client kind is opaque outside `zygo_core::client` (K§6.1.1, K§11 item 25): code in another crate cannot name
//! a client variant, match the kind or reach `Kind`; each case in `tests/ui/` must fail to compile with its `.stderr`.
//! The public face of `Agent` keeps its values (K-D3).

use zygo_core::Agent;

#[test]
fn code_outside_the_client_module_cannot_name_a_client() {
    trybuild::TestCases::new().compile_fail("tests/ui/*.rs");
}

#[test]
fn all_holds_each_client_once_in_id_order() {
    assert_eq!(Agent::ALL.map(|a| a.as_str()), ["claude-code", "opencode"]);
    assert_eq!(Agent::ALL.map(|a| a.as_str().parse::<Agent>().unwrap()), Agent::ALL);
    assert_ne!(Agent::ALL[0], Agent::ALL[1]);
}

#[test]
fn debug_prints_the_kind_name() {
    assert_eq!(Agent::ALL.map(|a| format!("{a:?}")), ["ClaudeCode", "OpenCode"]);
    assert_eq!(format!("{:?}", Some(Agent::DEFAULT)), "Some(ClaudeCode)");
}
