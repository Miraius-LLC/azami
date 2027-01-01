use azami_agent_runtime::agy::{ObservationReadError, StatusObservation};

#[test]
fn status_uses_the_current_conversation_and_discards_other_fields() {
    for id in ["first", "second"] {
        let payload = format!(
            r#"{{"conversation_id":"{id}","transcript_path":"private path","last_input":"private input","pid":123}}"#
        );
        let status = StatusObservation::read(payload.as_bytes()).unwrap();
        assert_eq!(status.conversation_id.as_deref(), Some(id));
        assert!(!format!("{status:?}").contains("private"));
    }
}

#[test]
fn status_can_withdraw_the_conversation() {
    for input in [r#"{"conversation_id":null}"#, r#"{"conversation_id":""}"#] {
        assert_eq!(
            StatusObservation::read(input.as_bytes())
                .unwrap()
                .conversation_id,
            None
        );
    }
}

#[test]
fn only_an_explicit_idle_callback_reports_idle() {
    let idle = br#"{"conversation_id":"current","agent_state":"idle"}"#;
    let busy = br#"{"conversation_id":"current","agent_state":"working"}"#;
    let unknown = br#"{"conversation_id":"current"}"#;
    assert!(StatusObservation::read(idle.as_slice()).unwrap().idle);
    assert!(!StatusObservation::read(busy.as_slice()).unwrap().idle);
    assert!(!StatusObservation::read(unknown.as_slice()).unwrap().idle);
    for (pending, shown) in [(",\"tool_confirmation_pending\":true", true), ("", false)] {
        let input = format!(r#"{{"conversation_id":null,"agent_state":"tool_use"{pending}}}"#);
        let status = StatusObservation::read(input.as_bytes()).unwrap();
        assert_eq!((status.idle, status.approval_shown), (false, shown));
    }
}

#[test]
fn status_rejects_invalid_or_ambiguous_conversations() {
    for input in [
        r#"{}"#,
        r#"{"conversation_id":1}"#,
        r#"{"conversation_id":"old","conversation_id":"new"}"#,
        r#"{"conversation_id":" second "}"#,
        r#"{"conversation_id":"id\u0000"}"#,
    ] {
        assert!(StatusObservation::read(input.as_bytes()).is_err());
    }
    let body = format!(r#"{{"conversation_id":"{}"}}"#, "x".repeat(257));
    assert!(matches!(
        StatusObservation::read(body.as_bytes()),
        Err(ObservationReadError::InvalidConversation)
    ));

    let mut body = br#"{"conversation_id":"current"}"#.to_vec();
    body.resize(64 * 1024 + 1, b' ');
    assert!(matches!(
        StatusObservation::read(body.as_slice()),
        Err(ObservationReadError::TooLarge)
    ));
}

#[test]
fn only_the_current_models_exhausted_quota_reports_a_reset() {
    let reset = |model: &str, quota: &str| {
        let payload = format!(
            r#"{{"conversation_id":"current","agent_state":"idle","model":{model},"quota":{quota}}}"#
        );
        let status = StatusObservation::read(payload.as_bytes()).unwrap();
        assert!(status.idle, "{payload}");
        assert_eq!(status.conversation_id.as_deref(), Some("current"));
        status.quota_resets_in
    };
    let model = r#"{"quota_bucket":"gemini-5h"}"#;
    assert_eq!(
        reset(
            model,
            r#"{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":4796}}"#
        ),
        Some(std::time::Duration::from_secs(4796))
    );
    for quota in [
        "null",
        "[]",
        "7",
        "{}",
        r#"{"gemini-5h":null}"#,
        r#"{"gemini-5h":{"remaining_fraction":0}}"#,
        r#"{"gemini-5h":{"remaining_fraction":"0","reset_in_seconds":60}}"#,
        r#"{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":"60"}}"#,
        r#"{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":0}}"#,
        r#"{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":-1}}"#,
        r#"{"gemini-5h":{"remaining_fraction":0.01,"reset_in_seconds":60}}"#,
        r#"{"3p-5h":{"remaining_fraction":0,"reset_in_seconds":60},"gemini-5h":{"remaining_fraction":0.5,"reset_in_seconds":60}}"#,
    ] {
        assert_eq!(reset(model, quota), None, "{quota}");
    }
    let exhausted = r#"{"gemini-5h":{"remaining_fraction":0,"reset_in_seconds":60}}"#;
    for model in ["null", "7", "{}", r#"{"quota_bucket":1}"#] {
        assert_eq!(reset(model, exhausted), None, "{model}");
    }
}
