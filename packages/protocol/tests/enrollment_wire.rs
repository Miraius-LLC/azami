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
