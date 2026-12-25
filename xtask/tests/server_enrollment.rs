#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{fs, path::Path, process::Command};

#[test]
fn image_enrollment_requires_revoked_credentials_to_be_rejected() {
    let fixture = tempfile::tempdir().unwrap();
    let docker = fixture.path().join("docker");
    let compiled = Command::new("rustc")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/server_enrollment_child.rs"))
        .arg("-o")
        .arg(&docker)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");

    let run = |refusal: &str, expected_steps: &str| {
        let state = fixture.path().join(refusal);
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args([
                "check-server-enrollment",
                "fixture",
                "https://localhost:8320",
            ])
            .env(
                "PATH",
                std::env::join_paths(
                    std::iter::once(fixture.path().to_owned())
                        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
                )
                .unwrap(),
            )
            .env("ENROLLMENT_FIXTURE", &state)
            .env("ENROLLMENT_REFUSAL", refusal)
            .output()
            .unwrap();
        assert_eq!(fs::read_to_string(state).unwrap(), expected_steps);
        assert!(
            !output
                .stdout
                .windows(b"ABCDE-FGHIJ".len())
                .any(|bytes| bytes == b"ABCDE-FGHIJ")
        );
        assert!(
            !output
                .stderr
                .windows(b"KLMNO-PQRST".len())
                .any(|bytes| bytes == b"KLMNO-PQRST")
        );
        output
    };
    let complete = "registered\napproved\nrestarted\nready\nresumed\nconnected\nrevoked\nrefused\n";
    let correct = run("remote_credential_rejected", complete);
    assert!(correct.status.success(), "{correct:?}");
    assert!(!String::from_utf8_lossy(&correct.stdout).contains("trial_cleanup_started"));
    let wrong = run("fixture_wrong_reason", complete);
    assert_eq!(wrong.status.code(), Some(1), "{wrong:?}");
    assert!(String::from_utf8_lossy(&wrong.stdout).contains("trial_cleanup_started"));
    assert!(
        String::from_utf8_lossy(&wrong.stderr)
            .contains("did not report remote_credential_rejected")
    );

    let terminal = run("enrollment_terminal_required", "registered\n");
    assert_eq!(terminal.status.code(), Some(1), "{terminal:?}");
    assert!(String::from_utf8_lossy(&terminal.stderr).contains("enrollment_terminal_required"));
}
