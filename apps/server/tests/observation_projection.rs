use azami_server::observations::{
    ObservationProjection, ObservationReport, PaneObservation, PaneView, ReportOutcome,
    SessionObservation,
};

fn pane(pane_id: &str, session_id: &str) -> PaneObservation {
    PaneObservation {
        window_seatable: false,
        alternate_target_id: None,
        target_kind: azami_protocol::azami::v1::ObservedTargetKind::Adapter,
        pane_id: pane_id.into(),
        window_id: None,
        workspace_id: None,
        label: None,
        owned_launch: None,
        session: Some(SessionObservation {
            ended_predecessor: None,
            window_rebind_verified: false,
            continuity_only: false,
            session_id: session_id.into(),
            agent_runtime_id: None,
            activity: None,
            foreground_launch: None,
        }),
    }
}

fn snapshot(panes: Vec<PaneObservation>) -> ObservationReport {
    ObservationReport::Snapshot(panes)
}

#[test]
fn reconnect_fences_old_reports_and_requires_a_new_snapshot() {
    let mut view = ObservationProjection::new("node-a", "first");
    let initial = snapshot(vec![pane("pane-a", "session-a")]);
    assert_eq!(
        view.report("node-a", "first", 1, initial.clone()),
        ReportOutcome::Accepted
    );
    let PaneView::Current(binding) = view.pane("pane-a") else {
        panic!("expected a current binding");
    };
    let previous = binding.revision.clone();

    view.reconnect("second");
    assert!(matches!(view.pane("pane-a"), PaneView::Stale(_)));
    assert!(matches!(view.pane("missing"), PaneView::Unavailable));
    assert_eq!(
        view.report("node-a", "first", 2, snapshot(vec![])),
        ReportOutcome::WrongConnection
    );
    assert_eq!(
        view.report("node-b", "second", 1, initial.clone()),
        ReportOutcome::WrongConnection
    );
    assert_eq!(
        view.report(
            "node-a",
            "second",
            1,
            ObservationReport::PaneUpdated(pane("pane-a", "session-b"))
        ),
        ReportOutcome::SnapshotRequired
    );
    assert_eq!(
        view.report("node-a", "second", 1, initial),
        ReportOutcome::Accepted
    );
    let PaneView::Current(binding) = view.pane("pane-a") else {
        panic!("expected a current binding");
    };
    assert_ne!(binding.revision, previous);
}

#[test]
fn a_gap_requires_a_newer_snapshot_and_expiry_fences_the_connection() {
    let mut view = ObservationProjection::new("node-a", "first");
    view.report(
        "node-a",
        "first",
        1,
        snapshot(vec![pane("pane-a", "session-a")]),
    );
    assert_eq!(
        view.report(
            "node-a",
            "first",
            3,
            ObservationReport::PaneRemoved("pane-a".into())
        ),
        ReportOutcome::SnapshotRequired
    );
    assert!(matches!(view.pane("pane-a"), PaneView::Stale(_)));
    assert_eq!(
        view.report("node-a", "first", 2, snapshot(vec![])),
        ReportOutcome::Superseded
    );
    assert_eq!(
        view.report("node-a", "first", 4, snapshot(vec![])),
        ReportOutcome::Accepted
    );
    assert!(matches!(view.pane("pane-a"), PaneView::Unavailable));

    view.report(
        "node-a",
        "first",
        5,
        ObservationReport::PaneUpdated(pane("pane-a", "session-a")),
    );
    view.expire("first");
    assert!(matches!(view.pane("pane-a"), PaneView::Stale(_)));
    assert_eq!(
        view.report("node-a", "first", 6, snapshot(vec![])),
        ReportOutcome::WrongConnection
    );
    view.reconnect("second");
    view.expire("first");
    assert_eq!(
        view.report("node-a", "second", 1, snapshot(vec![])),
        ReportOutcome::Accepted
    );
}

#[test]
fn retries_and_activity_changes_preserve_an_unaffected_binding() {
    let mut view = ObservationProjection::new("node-a", "first");
    let mut original = pane("pane-a", "session-a");
    let initial = snapshot(vec![original.clone()]);
    assert_eq!(
        view.report("node-a", "first", 1, initial.clone()),
        ReportOutcome::Accepted
    );
    assert_eq!(
        view.report("node-a", "first", 1, initial),
        ReportOutcome::Accepted
    );
    assert_eq!(
        view.report("node-a", "first", 1, snapshot(vec![])),
        ReportOutcome::ConflictingSequence
    );
    let PaneView::Current(binding) = view.pane("pane-a") else {
        panic!("expected a current binding");
    };
    let revision = binding.revision.clone();
    original.session.as_mut().expect("session").activity = Some("working".into());
    assert_eq!(
        view.report(
            "node-a",
            "first",
            2,
            ObservationReport::PaneUpdated(original)
        ),
        ReportOutcome::Accepted
    );
    assert_eq!(
        view.report(
            "node-a",
            "first",
            3,
            ObservationReport::PaneUpdated(pane("pane-b", "session-b"))
        ),
        ReportOutcome::Accepted
    );
    let PaneView::Current(binding) = view.pane("pane-a") else {
        panic!("expected the unaffected binding");
    };
    assert_eq!(binding.revision, revision);
    assert_eq!(
        binding
            .observation
            .session
            .as_ref()
            .and_then(|session| session.activity.as_deref()),
        Some("working")
    );
    view.report(
        "node-a",
        "first",
        4,
        ObservationReport::PaneUpdated(pane("pane-a", "replacement")),
    );
    let PaneView::Current(binding) = view.pane("pane-a") else {
        panic!("expected the replacement binding");
    };
    assert_ne!(binding.revision, revision);
}

#[test]
fn reported_continuity_loss_stays_stale_until_a_fresh_snapshot() {
    let mut view = ObservationProjection::new("node-a", "first");
    view.report(
        "node-a",
        "first",
        1,
        snapshot(vec![pane("pane-a", "session-a")]),
    );
    assert_eq!(
        view.report("node-a", "first", 2, ObservationReport::ContinuityLost),
        ReportOutcome::SnapshotRequired
    );
    assert!(matches!(view.pane("pane-a"), PaneView::Stale(_)));
    assert_eq!(
        view.report(
            "node-a",
            "first",
            3,
            ObservationReport::PaneUpdated(pane("pane-a", "session-b"))
        ),
        ReportOutcome::SnapshotRequired
    );
    assert_eq!(
        view.report("node-a", "first", 4, snapshot(vec![])),
        ReportOutcome::Accepted
    );
}

#[test]
fn duplicate_panes_cannot_replace_the_current_view() {
    let mut view = ObservationProjection::new("node-a", "first");
    let unique = snapshot(vec![pane("pane-a", "session-a")]);
    assert_eq!(
        view.report("node-a", "first", 1, unique.clone()),
        ReportOutcome::Accepted
    );
    assert_eq!(
        view.report(
            "node-a",
            "first",
            2,
            snapshot(vec![
                pane("pane-b", "session-b"),
                pane("pane-b", "session-c"),
            ]),
        ),
        ReportOutcome::InvalidReport
    );
    assert!(matches!(view.pane("pane-a"), PaneView::Current(_)));
    assert!(matches!(view.pane("pane-b"), PaneView::Unavailable));
    assert_eq!(
        view.report("node-a", "first", 2, unique),
        ReportOutcome::Accepted
    );
}

#[test]
fn replacing_a_foreground_launch_invalidates_its_binding_revision() {
    let mut projection = ObservationProjection::new("node", "generation");
    let observed = |launch: char| {
        let mut pane = pane("pane", "same-session");
        pane.session.as_mut().unwrap().foreground_launch = Some(launch.to_string().repeat(64));
        pane
    };
    assert_eq!(
        projection.report("node", "generation", 1, snapshot(vec![observed('a')])),
        ReportOutcome::Accepted
    );
    let PaneView::Current(first) = projection.pane("pane") else {
        panic!("initial observation")
    };
    let first = first.revision.clone();
    assert_eq!(
        projection.report(
            "node",
            "generation",
            2,
            ObservationReport::PaneUpdated(observed('b'))
        ),
        ReportOutcome::Accepted
    );
    let PaneView::Current(second) = projection.pane("pane") else {
        panic!("replacement observation")
    };
    assert_ne!(&first, &second.revision);
}
