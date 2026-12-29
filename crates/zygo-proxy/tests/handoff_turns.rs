//! Contract for the session handoff counter.

use zygo_proxy::client::{ClientError, SessionClient};

#[test]
fn handoff_client_exposes_conversation_counter() {
    let _: fn(&SessionClient) -> Result<Option<u64>, ClientError> = SessionClient::handoff_turns;
    let _: fn(&SessionClient, &str) -> Result<(), ClientError> = SessionClient::start_conversation;
}

#[test]
fn recorded_lead_shapes_are_positively_classified() {
    let samples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/claude-code/requests/handoff-lead.json"
    ))
    .unwrap();
    let samples = samples.as_array().unwrap();
    assert_eq!(samples.len(), 4);
    for mode in ["outside", "inside"] {
        for phase in ["original", "successor"] {
            let sample = samples.iter().find(|s| s["mode"] == mode && s["phase"] == phase).unwrap();
            assert_eq!(sample["route"], "/v1/messages");
            assert_eq!(sample["class"], "main");
            assert_eq!(sample["worker_marker_present"], false);
        }
    }
}
