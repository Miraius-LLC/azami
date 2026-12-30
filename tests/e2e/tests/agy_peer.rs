#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::{
    io::Write as _,
    process::{Command, Stdio},
};

use serde_json::{Value, json};

#[test]
fn isolated_peer_emits_hook_events_for_the_current_conversation() {
    let directory = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_azami-e2e-peer"))
        .args(["agy-peer", "conversation-a"])
        .env_clear()
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let sent = [
        json!({"prompt": "Test marker A"}),
        json!({"start": "conversation-b"}),
        json!({"prompt": "Test marker B"}),
    ]
    .into_iter()
    .try_for_each(|command| writeln!(input, "{command}"));
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    sent.unwrap();
    let events: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        events,
        [
            json!({"hookEventName":"SessionStart","conversationId":"conversation-a"}),
            json!({"hookEventName":"PreInvocation","conversationId":"conversation-a","lastUserInput":"Test marker A"}),
            json!({"hookEventName":"Stop","conversationId":"conversation-a","fullyIdle":true,"continuationActive":false}),
            json!({"hookEventName":"SessionStart","conversationId":"conversation-b"}),
            json!({"hookEventName":"PreInvocation","conversationId":"conversation-b","lastUserInput":"Test marker B"}),
            json!({"hookEventName":"Stop","conversationId":"conversation-b","fullyIdle":true,"continuationActive":false}),
        ]
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    let path = directory.path().to_owned();
    directory.close().unwrap();
    assert!(!path.exists());
}
