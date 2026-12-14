#[test]
fn offline_candidate_publication_and_workflow_fixtures() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let output = std::process::Command::new("python3")
        .arg(root.join(".config/release/test-candidate.py"))
        .output()
        .expect("python3 runs offline release fixtures");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
