#[test]
#[cfg(unix)]
fn native_router_login_catalog_lifecycle_cancellation_and_offline_restore() {
    let status = std::process::Command::new("python3")
        .args([
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/llama_router.py"),
            env!("CARGO_BIN_EXE_pi-port"),
        ])
        .status()
        .unwrap();
    assert!(status.success());
}
