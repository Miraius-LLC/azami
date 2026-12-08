use azami_protocol::azami::v1::{
    ObservationContinuityLost, ObservationContinuityReason, ObservationSnapshot, ObservedPane,
    ObservedSession, ReportObservationsRequest, ReportObservationsResponse,
    report_observations_request::Report, report_observations_response::Outcome,
};
use buffa::Message;

fn roundtrip<T: Message + Default>(value: &T) -> T {
    T::decode_from_slice(&value.encode_to_vec()).expect("decode observation message")
}

#[test]
fn snapshot_distinguishes_an_empty_view_from_a_missing_payload() {
    let report = ReportObservationsRequest {
        connection_generation: "generation".into(),
        sequence: 1,
        report: Some(Report::Snapshot(Box::default())),
        ..Default::default()
    };
    assert_eq!(roundtrip(&report), report);
    assert_ne!(
        roundtrip(&report),
        roundtrip(&ReportObservationsRequest {
            report: None,
            ..report
        })
    );
}

#[test]
fn snapshots_and_ordered_changes_preserve_pane_and_session_facts() {
    let pane = ObservedPane {
        pane_id: "pane-1".into(),
        label: Some("Workspace".into()),
        session: ObservedSession {
            session_id: "session-1".into(),
            agent_runtime_id: Some("claude-code".into()),
            activity: None,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    let mut report = ReportObservationsRequest {
        connection_generation: "generation".into(),
        sequence: 1,
        report: Some(Report::Snapshot(Box::new(ObservationSnapshot {
            panes: vec![pane.clone()],
            ..Default::default()
        }))),
        ..Default::default()
    };
    assert_eq!(roundtrip(&report), report);

    report.sequence += 1;
    report.report = Some(Report::PaneUpdated(Box::new(ObservedPane {
        session: Default::default(),
        ..pane.clone()
    })));
    assert_eq!(roundtrip(&report), report);

    report.sequence += 1;
    report.report = Some(Report::PaneRemovedId(pane.pane_id));
    assert_eq!(roundtrip(&report), report);
}

#[test]
fn continuity_loss_and_resynchronization_have_distinct_wire_outcomes() {
    let report = ReportObservationsRequest {
        connection_generation: "generation".into(),
        sequence: 4,
        report: Some(Report::ContinuityLost(Box::new(
            ObservationContinuityLost {
                reason: ObservationContinuityReason::Gap.into(),
                ..Default::default()
            },
        ))),
        ..Default::default()
    };
    assert_eq!(roundtrip(&report), report);

    for outcome in [
        Outcome::AcceptedSequence(4),
        Outcome::SnapshotRequired(Box::default()),
    ] {
        let response = ReportObservationsResponse {
            outcome: Some(outcome),
            ..Default::default()
        };
        assert_eq!(roundtrip(&response), response);
    }
}
