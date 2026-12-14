//! Explicit discovery must not fall back to Operator configuration or expose secrets.
use std::process::Command;

#[test]
fn missing_local_pane_is_failure_without_operator_fallback() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        vec!["member", "show"],
        vec!["member", "list"],
        vec!["member", "show", "coordinator"],
        vec!["task", "list"],
        vec!["member", "add", "helper@pane", "--team", "run:x"],
        vec!["task", "write", "--task", "task:x", "--kind", "result"],
        vec!["task", "write", "--kind", "result"],
        vec!["task", "read"],
        vec!["team", "show"],
        vec!["team", "list"],
        vec!["pane", "list"],
    ] {
        for prefix in [vec![], vec!["--lang", "ja"], vec!["--json"]] {
            let output = Command::new(env!("CARGO_BIN_EXE_azami"))
                .env_clear()
                .env("HOME", home.path())
                .env("AZAMI_TOKEN", "secret-operator-sentinel")
                .env("AZAMI_SERVER_URL", "not-a-valid-url")
                .current_dir(home.path())
                .args(&prefix)
                .args(&args)
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            let error = String::from_utf8(output.stderr).unwrap();
            assert!(!error.contains("secret-operator-sentinel"));
            assert!(!error.contains("not-a-valid-url"));
            assert!(
                error.contains("client_member_credential_rejected"),
                "{error}"
            );
            if prefix == ["--json"] {
                let value: serde_json::Value = serde_json::from_str(&error).unwrap();
                assert!(
                    value["next_commands"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                );
            }
        }
    }
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}
