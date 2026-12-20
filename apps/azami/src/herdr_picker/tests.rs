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
        operator: Err(PickerError::MissingOperatorCredential),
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
            PickerError::InvalidTeamName,
        ),
        (
            "example",
            vec![(first.clone(), 0), (second.clone(), 0)],
            PickerError::ConflictingSeats,
        ),
        (
            "example",
            vec![(second.clone(), 1)],
            PickerError::CoordinatorUnassigned,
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
        Some(PickerError::DraftTargetChanged),
    );
    assert!(host.reviewed.is_none());
}

#[test]
fn rejected_operator_setup_exposes_messages_without_private_details() {
    for (failure, readable, expected) in [
        (
            Failure::MissingFormationServerOrigin,
            true,
            PickerError::MissingServerOrigin,
        ),
        (
            Failure::MissingOperatorCredential,
            true,
            PickerError::MissingOperatorCredential,
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            true,
            PickerError::UnreadableOperatorCredential,
        ),
        (
            Failure::InvalidConfiguration {
                diagnostic: "private fixture".into(),
            },
            false,
            PickerError::InvalidSettings,
        ),
    ] {
        assert_eq!(operator_setup_error(failure, readable), expected);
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

#[tokio::test]
async fn pending_create_blocks_preview_and_apply_until_original_lookup_succeeds() {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use azami_client::Credential;
    use azami_protocol::azami::v1::{
        FORMATION_SERVICE_READ_PICKER_VIEW_SPEC, FORMATION_SERVICE_START_RUN_SPEC,
        HANDSHAKE_SERVICE_HANDSHAKE_SPEC, HandshakeRequest, HandshakeResponse, PeerCompatibility,
        ReadPickerViewRequest, ReadPickerViewResponse, StartRunRequest, StartRunResponse,
        handshake_response,
    };
    use connectrpc::{Response, handler::FnHandler};

    #[derive(Default)]
    struct Calls {
        starts: Vec<StartRunRequest>,
        lookups: Vec<ReadPickerViewRequest>,
    }

    let calls = Arc::new(Mutex::new(Calls::default()));
    let start = FORMATION_SERVICE_START_RUN_SPEC;
    let view = FORMATION_SERVICE_READ_PICKER_VIEW_SPEC;
    let handshake = HANDSHAKE_SERVICE_HANDSHAKE_SPEC;
    let service = connectrpc::Router::new()
        .route(
            handshake.service(),
            handshake.method(),
            FnHandler::new(|_, _: HandshakeRequest| async {
                Ok(Response::new(HandshakeResponse {
                    peer: PeerCompatibility {
                        version: 1,
                        minimum_supported_version: 1,
                        capabilities: vec![azami_protocol::ENROLLED_TEAM_CREATE_CAPABILITY.into()],
                        ..Default::default()
                    }
                    .into(),
                    outcome: Some(handshake_response::Outcome::NegotiatedVersion(1)),
                    ..Default::default()
                }))
            }),
        )
        .route(
            start.service(),
            start.method(),
            FnHandler::new({
                let calls = Arc::clone(&calls);
                move |_, request: StartRunRequest| {
                    let calls = Arc::clone(&calls);
                    async move {
                        calls.lock().unwrap().starts.push(request);
                        // A response whose identity does not match the submitted
                        // Command ID leaves the existing create client uncertain.
                        Ok(Response::new(StartRunResponse::default()))
                    }
                }
            }),
        )
        .route(
            view.service(),
            view.method(),
            FnHandler::new({
                let calls = Arc::clone(&calls);
                move |_, request: ReadPickerViewRequest| {
                    let calls = Arc::clone(&calls);
                    async move {
                        let mut calls = calls.lock().unwrap();
                        calls.lookups.push(request);
                        let mut reply = ReadPickerViewResponse::default();
                        if calls.lookups.len() == 2 {
                            let original = &calls.starts[0];
                            reply.committed_worker_create = StartRunResponse {
                                run_id: azami_client::start_run_id(&original.command_id),
                                team_name: original.team_name.clone(),
                                ..Default::default()
                            }
                            .into();
                        }
                        Ok(Response::new(reply))
                    }
                }
            }),
        )
        .into_axum_service();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let client = Client::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        2000,
        Credential::Worker("fixture-worker".into()),
    )
    .unwrap();
    let router = Router::new()
        .route_service(handshake.procedure, service.clone())
        .route_service(start.procedure, service.clone())
        .route_service(view.procedure, service);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let mut host = host();
    let lead = target(&mut host, "lead");
    host.enrolled = Some(Enrolled::fixture(client, "lead", "internal-session"));
    let seats = [(lead, 0)];
    host.preview("first-team", FORMATION, &seats).unwrap();
    assert!(matches!(
        host.apply().await.unwrap(),
        Outcome::Unknown { .. }
    ));
    assert_eq!(calls.lock().unwrap().starts.len(), 1);
    let preview = host.preview("second-team", FORMATION, &seats).err();
    let apply = host.apply().await.err();
    assert_eq!(
        (preview, apply),
        (
            Some(PickerError::PendingCreate),
            Some(PickerError::PendingCreate)
        ),
    );

    assert!(host.lookup().await.is_none());
    assert_eq!(
        host.preview("second-team", FORMATION, &seats).err(),
        Some(PickerError::PendingCreate),
    );
    assert_eq!(
        host.lookup().await.unwrap().name.as_deref(),
        Some("first-team")
    );
    assert!(host.preview("second-team", FORMATION, &seats).is_ok());

    let calls = calls.lock().unwrap();
    let [original] = calls.starts.as_slice() else {
        panic!("only the original creation should be submitted");
    };
    assert_eq!(calls.lookups.len(), 2);
    for lookup in &calls.lookups {
        assert_eq!(
            lookup.worker_create_command_id.as_ref(),
            Some(&original.command_id)
        );
        assert_eq!(lookup.worker_create, original.worker_create);
    }
    server.abort();
}
