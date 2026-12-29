use zygo_core::session_dir::SessionDir;
use zygo_workspace::handoff::sent_clear;

#[test]
fn no_transfer_has_not_sent_clear() {
    let temp = tempfile::tempdir().unwrap();
    let dir = SessionDir::new(temp.path().join("session"));
    dir.create().unwrap();
    assert!(!sent_clear(&dir, "conversation", "nonce").unwrap());
}
