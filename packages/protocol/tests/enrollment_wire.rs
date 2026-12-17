use azami_protocol::{
    CODE_ENROLLMENT_CAPABILITY, ENROLLMENT_CAPABILITY, ENROLLMENT_CREDENTIAL_HEADER,
    azami::v1::{
        ENROLLMENT_SERVICE_ENROLL_SPEC, EnrollRequest, EnrollResponse, Enrollment,
        EnrollmentRejection, EnrollmentScope, enroll_response, enrollment_rejection,
    },
};
use buffa::Message;

#[test]
fn code_enrollment_preserves_legacy_pairing_wire() {
    assert_eq!(
        ENROLLMENT_SERVICE_ENROLL_SPEC.procedure,
        "/azami.v1.EnrollmentService/Enroll"
    );
    assert_eq!(ENROLLMENT_CAPABILITY, "auth.enrollment");
    assert_eq!(ENROLLMENT_CREDENTIAL_HEADER, "azami-enrollment-credential");
    assert_ne!(CODE_ENROLLMENT_CAPABILITY, ENROLLMENT_CAPABILITY);

    let request = EnrollRequest {
        scope: EnrollmentScope::Worker.into(),
        ..Default::default()
    };
    assert_eq!(request.encode_to_vec(), [0x08, 0x02]);

    let enrolled = EnrollResponse {
        outcome: Enrollment {
            scope: EnrollmentScope::Worker.into(),
            node_id: Some("n".into()),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    assert_eq!(enrolled.encode_to_vec(), [0x0a, 5, 0x08, 2, 0x12, 1, b'n']);
    let refusal = EnrollResponse::decode_from_slice(&[0x12, 2, 0x08, 3]).unwrap();
    let Some(enroll_response::Outcome::Rejection(rejection)) = refusal.outcome else {
        panic!("expected legacy pairing rejection");
    };
    assert_eq!(
        *rejection,
        EnrollmentRejection {
            code: enrollment_rejection::Code::PairingRevoked.into(),
            ..Default::default()
        }
    );
}

#[test]
fn generated_enrollment_debug_redacts_secrets_in_all_message_forms() {
    use azami_protocol::azami::v1::{
        CodeEnrollmentBearerProof, CodeEnrollmentProofRequest, CompleteCodeEnrollmentRequest,
        CompleteCodeEnrollmentRequestOwnedView, DecideCodeEnrollmentRequest,
        DecideCodeEnrollmentRequestOwnedView, PreviewCodeEnrollmentRequest,
        PreviewCodeEnrollmentRequestOwnedView, StartCodeEnrollmentRequest,
        StartCodeEnrollmentRequestOwnedView, StartCodeEnrollmentResponse,
        StartCodeEnrollmentResponseOwnedView, StartedCodeEnrollment,
    };

    fn check_debug(message: &dyn std::fmt::Debug, redaction_count: usize) {
        let debug = format!("{message:?}");
        assert_eq!(debug.matches("[REDACTED]").count(), redaction_count);
        for secret in [
            "sample-code",
            "sample-phrase",
            "211, 212, 213",
            "221, 222, 223",
        ] {
            assert!(!debug.contains(secret));
        }
    }

    macro_rules! check_forms {
        ($message:expr, $owned_view:ty, $count:expr) => {{
            let message = $message;
            let view = <$owned_view>::from_owned(&message).unwrap();
            check_debug(&message, $count);
            check_debug(&view, $count);
            check_debug(view.view(), $count);
        }};
    }

    check_forms!(
        StartCodeEnrollmentRequest {
            requester_proof: vec![211, 212, 213],
            ..Default::default()
        },
        StartCodeEnrollmentRequestOwnedView,
        1
    );
    check_forms!(
        StartCodeEnrollmentResponse {
            outcome: StartedCodeEnrollment {
                code: Some("sample-code".into()),
                verification_phrase: Some("sample-phrase".into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        },
        StartCodeEnrollmentResponseOwnedView,
        2
    );
    check_forms!(
        PreviewCodeEnrollmentRequest {
            code: "sample-code".into(),
            ..Default::default()
        },
        PreviewCodeEnrollmentRequestOwnedView,
        1
    );
    check_forms!(
        DecideCodeEnrollmentRequest {
            verification_phrase: Some("sample-phrase".into()),
            ..Default::default()
        },
        DecideCodeEnrollmentRequestOwnedView,
        1
    );
    check_forms!(
        CompleteCodeEnrollmentRequest {
            proof: CodeEnrollmentProofRequest {
                requester_proof: vec![211, 212, 213],
                ..Default::default()
            }
            .into(),
            candidates: vec![CodeEnrollmentBearerProof {
                bearer: vec![221, 222, 223],
                ..Default::default()
            }],
            ..Default::default()
        },
        CompleteCodeEnrollmentRequestOwnedView,
        2
    );
}
