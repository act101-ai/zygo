#[test]
fn agy_launch_registers_native_client() {
    assert!("agy".parse::<zygo_core::client::Agent>().is_ok());
}
