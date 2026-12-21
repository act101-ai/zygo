//! K§6.1.2 concern 8 (CC-8): the kind lists and the per-kind rules of the config read the descriptor.
use zygo_config::{kinds_where, or_list, takes_config_dir, takes_pool, LOADOUT_KINDS};
use zygo_core::Agent;

#[test]
fn loadout_kinds_are_the_client_ids_then_shell() {
    assert_eq!(LOADOUT_KINDS, ["agy", "claude-code", "opencode", "shell"]);
    let ids: Vec<&str> = Agent::ALL.iter().map(|a| a.spec().id).collect();
    assert_eq!(LOADOUT_KINDS[..Agent::COUNT], ids[..]);
    assert_eq!(LOADOUT_KINDS[Agent::COUNT], "shell");
}

#[test]
fn or_list_joins_as_the_config_texts_do() {
    assert_eq!(or_list::<&str>(&[]), "");
    assert_eq!(or_list(&["a"]), "a");
    assert_eq!(or_list(&["a", "b"]), "a or b");
    assert_eq!(or_list(&["a", "b", "c"]), "a, b or c");
    let quoted: Vec<String> = LOADOUT_KINDS.iter().map(|k| format!("\"{k}\"")).collect();
    assert_eq!(or_list(&quoted), "\"agy\", \"claude-code\", \"opencode\" or \"shell\"");
}

#[test]
fn per_kind_rules_read_the_descriptor() {
    assert_eq!(kinds_where(takes_config_dir), ["claude-code"]);
    // A§5.8: `takes_pool` reads the client's Claude credential and its config directory.
    assert_eq!(kinds_where(takes_pool), ["claude-code"]);
    assert_eq!(kinds_where(|s| s.passthrough_credential.is_some()), ["claude-code"]);
    assert_eq!(kinds_where(|_| true), ["agy", "claude-code", "opencode"]);
    // R§9.2: the default member set takes pool directories, so the default client takes a pool.
    assert!(takes_pool(Agent::DEFAULT.spec()));
}
