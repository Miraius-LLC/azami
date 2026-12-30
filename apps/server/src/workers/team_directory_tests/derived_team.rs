use azami_protocol::{
    FORMATION_PREPARATION_HEADER,
    azami::v1::{
        ApplySeatingPlanRequest, ExecuteFormationEntryRequest, PrepareFormationEntryRequest,
        SeatAdd, SeatTarget, StartRunRequest, StartRunResponse,
    },
    formation_entry::Intent,
};
use reqwest::StatusCode;

use super::*;

#[tokio::test]
async fn sqlite_derived_team_rejects_a_member_bearer_after_node_revocation() {
    Fixture::sqlite(derived_team_requires_current_node).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_derived_team_rejects_a_member_bearer_after_node_revocation() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(derived_team_requires_current_node)
        .await;
}

async fn derived_team_requires_current_node(fixture: &mut Fixture) {
    fixture.seed("a", "operator").await;
    fixture.observe(1, "a").await;
    let bearer = fixture.credential("leader", "a").await;
    let pane = fixture
        .transport
        .connections
        .picker_observations()
        .into_iter()
        .find(|observation| observation.pane.pane_id == "a")
        .unwrap();
    let submit = async |command: &str| {
        fixture
            .rpc("FormationService/StartRun", &bearer)
            .body(
                encode_proto(&StartRunRequest {
                    team_name: command.into(),
                    command_id: command.into(),
                    formation_toml:
                        "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n"
                            .into(),
                    source_run_id: Some("a".into()),
                    initial_seats: vec![SeatAdd {
                        role_id: "lead".into(),
                        member_id: "leader".into(),
                        target: SeatTarget {
                            node_id: "node".into(),
                            pane_id: "a".into(),
                            session_id: "a".into(),
                            binding_revision: pane.binding_revision.clone().unwrap(),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let storage = &fixture.transport.storage;
    let authority = [119; 32];
    storage
        .configure_enrollment_registry(Some(&authority), None, false)
        .await
        .unwrap();

    let original = "derived-before-revocation";
    let response = submit(original).await.error_for_status().unwrap();
    let created: StartRunResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    let run = RunId(azami_protocol::start_run_id(original));
    assert_eq!(created.run_id, run.0);
    let recorded = storage.read_run_events(&run).await.unwrap();
    assert_eq!(recorded.len(), 2);
    let worker = digest("directory-worker");
    storage
        .set_worker_display_name("node", &fixture.origin, &worker, Some("Test workstation"))
        .await
        .unwrap();
    let inventory = storage.node_inventory(&fixture.origin, "").await.unwrap();
    let node = inventory
        .entries
        .iter()
        .find(|entry| entry.id == "node")
        .unwrap();
    assert_eq!(node.display_name.as_deref(), Some("Test workstation"));
    assert!(
        node.coordinator_teams
            .iter()
            .any(|team| team.team_name.as_deref() == Some(original)
                && team.run_id == run.0
                && team.member_id == "leader")
    );

    let seating_intent = br#"[2,[],[],[]]"#;
    let intent = Intent::MemberSeating(seating_intent);
    let preparation = fixture
        .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
        .body(
            encode_proto(&PrepareFormationEntryRequest {
                version: 1,
                route: i32::from(intent.route() as u8).into(),
                team_id: "a".into(),
                pane_id: "a".into(),
                session_id: "a".into(),
                command_id: "seating-after-revocation".into(),
                payload_digest: intent.payload_digest().to_vec(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let source = RunId("a".into());
    let source_events = storage.read_run_events(&source).await.unwrap();

    // Advance the same writer as local Node deletion while leaving the live
    // projection intact, as it can be before the revocation's cleanup runs.
    let affected = storage
        .revoke_worker_as_bootstrap("node", &fixture.origin, &authority)
        .await
        .unwrap()
        .unwrap();
    assert!(
        affected
            .coordinator_teams
            .unwrap()
            .iter()
            .any(|team| team.team_name.as_deref() == Some(original)
                && team.run_id == run.0
                && team.member_id == "leader")
    );
    let after = storage.node_inventory(&fixture.origin, "").await.unwrap();
    let revoked = after
        .entries
        .iter()
        .find(|entry| entry.id == "node")
        .unwrap();
    assert_eq!(revoked.state, "revoked_recovery_pending");
    assert!(
        revoked
            .coordinator_teams
            .iter()
            .any(|team| team.run_id == run.0)
    );
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {bearer}").parse().unwrap(),
    );
    assert!(
        fixture
            .transport
            .authenticate_member(&headers, false)
            .await
            .is_ok()
    );

    let seating = ApplySeatingPlanRequest {
        run_id: "a".into(),
        seating_plan_revision: "0".into(),
        command_id: "seating-after-revocation".into(),
        seating_intent: Some(seating_intent.to_vec()),
        ..Default::default()
    };
    let direct = fixture
        .rpc("FormationService/ApplySeatingPlan", &bearer)
        .body(encode_proto(&seating).unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(direct.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(direct.bytes().await.unwrap().is_empty());
    let execute = fixture
        .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
        .header(
            FORMATION_PREPARATION_HEADER,
            preparation.headers()[FORMATION_PREPARATION_HEADER].clone(),
        )
        .body(
            encode_proto(&ExecuteFormationEntryRequest {
                command: Some(seating.into()),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    let status = execute.status();
    let diagnostic = execute.text().await.unwrap();
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{diagnostic}");
    assert_eq!(
        source_events,
        storage.read_run_events(&source).await.unwrap()
    );

    let denied = "derived-after-revocation";
    for command in [denied, original] {
        let response = submit(command).await;
        let status = response.status();
        let body = response.text().await.unwrap();
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{command}: {body}");
        assert!(body.contains("worker_credential_rejected"), "{body}");
    }
    assert!(
        storage
            .read_run_events(&RunId(azami_protocol::start_run_id(denied)))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(storage.read_run_events(&run).await.unwrap(), recorded);
}
