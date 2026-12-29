use zygo_config::handoff::resolve_handoff;

#[test]
fn precedence_and_invalid_values() {
    assert_eq!(resolve_handoff(&[]).0, None);
    assert_eq!(resolve_handoff(&[("user", "10"), ("profile", "off")]).0, None);
    assert_eq!(resolve_handoff(&[("user", "10"), ("profile", "bad")]).0, Some(10));
    for value in ["0", "-1", "18446744073709551616", "", "1k"] {
        let (result, warnings) = resolve_handoff(&[("user", "10"), ("profile", value)]);
        assert_eq!(result, Some(10));
        assert_eq!(warnings.len(), 1);
    }
}
