use super::*;

const FORMATION: &str = r#"
version = 1
id = "release-prep"
coordinator = "Lead"

[[roles]]
id = "Lead"

[[roles]]
id = "Verify"
"#;

fn host() -> PickerHost {
    PickerHost {
        settings: None,
        operator: Err("herdr-picker-operator-missing"),
        teams: HashSet::new(),
        enrolled: None,
        targets: HashMap::new(),
        reviewed: None,
        pending: None,
    }
}

fn target(host: &mut PickerHost, pane: &str) -> Target {
    let target = Target {
        node: "fixture".into(),
        pane: pane.into(),
        revision: "fixture-revision".into(),
    };
    host.targets.insert(
        target.clone(),
        Binding {
            node: target.node.clone(),
            pane: pane.into(),
            session: "internal-session".into(),
            revision: target.revision.clone(),
        },
    );
    target
}

#[test]
fn preview_checks_name_coordinator_and_each_fresh_target() {
    let mut host = host();
    let first = target(&mut host, "first");
    let second = target(&mut host, "second");
    for (name, seats, error) in [
        (
            "Invalid Team Name",
            vec![(first.clone(), 0)],
            "herdr-picker-name-invalid",
        ),
        (
            "example",
            vec![(first.clone(), 0), (second.clone(), 0)],
            "herdr-picker-conflict",
        ),
        (
            "example",
            vec![(second.clone(), 1)],
            "herdr-picker-coordinator-required",
        ),
    ] {
        assert_eq!(host.preview(name, FORMATION, &seats).err(), Some(error));
        assert!(host.reviewed.is_none());
    }
    let reviewed = host
        .preview(
            "example",
            FORMATION,
            &[(second.clone(), 1), (first.clone(), 0)],
        )
        .unwrap();
    assert_eq!(reviewed.seats[0].binding, first);
    assert_eq!(reviewed.seats[1].binding, second);
    let captured = host.reviewed.as_ref().unwrap();
    assert_eq!(captured.formation, FORMATION);
    assert_eq!(captured.seats[0].binding.session, "internal-session");

    host.targets.remove(&first);
    assert_eq!(
        host.preview("example", FORMATION, &[(first, 0)]).err(),
        Some("herdr-picker-changed"),
    );
    assert!(host.reviewed.is_none());
}

#[test]
fn rejected_operator_setup_exposes_messages_without_private_details() {
    for (failure, readable, expected) in [
        (
            Failure::MissingFormationServerOrigin,
            true,
            "herdr-picker-endpoint-help",
        ),
        (
            Failure::MissingOperatorCredential,
            true,
            "herdr-picker-operator-missing",
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            true,
            "herdr-picker-operator-unreadable",
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            false,
            "herdr-picker-settings-error",
        ),
    ] {
        assert_eq!(operator_setup_message(failure, readable), expected);
    }
}

#[test]
fn duplicate_target_evidence_is_unavailable_to_the_picker() {
    use azami_client::{ObservedPane, ObservedSession, PickerPaneObservation};
    let row = |session: &str| PickerPaneObservation {
        node_id: "node".into(),
        pane: ObservedPane {
            pane_id: "same-pane".into(),
            session: ObservedSession {
                session_id: session.into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
        .into(),
        freshness: ObservationFreshness::Current.into(),
        binding_revision: Some("same-revision".into()),
        ..Default::default()
    };
    let mut targets = HashMap::new();
    let panes = observations(
        ReadPickerViewResponse {
            panes: vec![row("old"), row("current")],
            ..Default::default()
        },
        |binding| binding.session == "current",
        &mut targets,
    );
    assert_eq!(panes.len(), 2);
    assert!(targets.is_empty());
    assert!(panes.iter().all(|pane| {
        !pane.source && pane.binding.is_none() && matches!(pane.state, PaneState::Unavailable)
    }));
}
