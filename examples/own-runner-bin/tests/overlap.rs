use std::process::Command;

#[test]
fn overlapping_calls_keep_their_replies() {
    let output = Command::new("python3")
        .args([
            "-I",
            "-B",
            "tests/overlap.py",
            env!("CARGO_BIN_EXE_modal_runner"),
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("python3 must be available to test the adapters");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
