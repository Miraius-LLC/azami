use azami_agent_runtime::agy::{HookEvent, HookObservation, HookReadError, NoticeInvocation};

#[test]
fn matches_only_the_exact_first_top_level_input() {
    let input = r#"{"hookEventName":"PreInvocation","conversationId":"current","rootConversationId":"current","invocationNum":0,"lastUserInput":"Azami Message 1234abcd."}"#;
    let observation = NoticeInvocation::read(input.as_bytes()).unwrap();
    assert!(!observation.is_later());
    assert!(observation.matches("current", "Azami Message 1234abcd."));
    assert!(!observation.matches("other", "Azami Message 1234abcd."));
    assert!(!observation.matches("current", "Azami Message 1234abcd.\n"));
    for (old, new) in [
        ("PreInvocation", "Stop"),
        (r#""invocationNum":0,"#, ""),
        (r#""rootConversationId":"current","#, ""),
        (
            r#""rootConversationId":"current""#,
            r#""rootConversationId":"parent""#,
        ),
    ] {
        assert!(NoticeInvocation::read(input.replace(old, new).as_bytes()).is_err());
    }
    let later = input.replace(r#""invocationNum":0"#, r#""invocationNum":1"#);
    assert!(NoticeInvocation::read(later.as_bytes()).unwrap().is_later());
}

#[test]
fn reads_supported_events_as_identity_only() {
    for (event, expected) in [
        ("SessionStart", HookEvent::SessionStart),
        ("PreInvocation", HookEvent::PreInvocation),
        ("Stop", HookEvent::Stop),
    ] {
        let json = format!(
            r#"{{"hookEventName":"{event}","conversationId":"current","rootConversationId":"current","lastUserInput":"private draft","transcriptPath":"private path"}}"#
        );
        let observation = HookObservation::read(json.as_bytes()).unwrap();
        assert_eq!(observation.event, expected);
        assert_eq!(observation.conversation_id, "current");
        assert!(!format!("{observation:?}").contains("private"));
    }
}

#[test]
fn rejects_unqualified_hook_identity() {
    for json in [
        r#"{"hookEventName":"PreInvocation","conversationId":""}"#,
        r#"{"hookEventName":"PreInvocation","conversationId":" current "}"#,
        r#"{"hookEventName":"PreInvocation","conversationId":"bad\u0000id"}"#,
        r#"{"hookEventName":"PreInvocation","conversationId":"child","rootConversationId":"parent"}"#,
        r#"{"hookEventName":"SessionStart","conversationId":"current","conversationId":"different"}"#,
        r#"{"hookEventName":"UserPromptSubmit","conversationId":"current"}"#,
        r#"{"hookEventName":"SessionStart","session_id":"current"}"#,
    ] {
        assert!(HookObservation::read(json.as_bytes()).is_err(), "{json}");
    }
    let long_id = "x".repeat(257);
    let json = format!(r#"{{"hookEventName":"SessionStart","conversationId":"{long_id}"}}"#);
    assert!(matches!(
        HookObservation::read(json.as_bytes()),
        Err(HookReadError::InvalidConversation)
    ));
}

#[test]
fn bounds_input_before_decoding() {
    let json = br#"{"hookEventName":"SessionStart","conversationId":"current"}"#;
    let mut input = json.to_vec();
    input.resize(64 * 1024, b' ');
    assert!(HookObservation::read(input.as_slice()).is_ok());
    input.push(b' ');
    assert!(matches!(
        HookObservation::read(input.as_slice()),
        Err(HookReadError::TooLarge)
    ));
}
