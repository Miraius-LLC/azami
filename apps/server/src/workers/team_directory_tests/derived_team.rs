use azami_protocol::azami::v1::{SeatAdd, SeatTarget, StartRunRequest, StartRunResponse};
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

    // Advance the same writer as local Node deletion while leaving the live
    // projection intact, as it can be before the revocation's cleanup runs.
    assert!(
        storage
            .revoke_worker_as_bootstrap("node", &fixture.origin, &authority)
            .await
            .unwrap()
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
