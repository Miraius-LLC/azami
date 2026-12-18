#[test]
fn offline_candidate_publication_and_workflow_fixtures() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let output = std::process::Command::new("bun")
        .args(["test", "--timeout", "30000"])
        .arg(root.join(".config/release/test-candidate.test.ts"))
        .output()
        .expect("Bun runs offline release fixtures");
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
