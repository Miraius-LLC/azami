use super::*;
use azami_application::{RunCommand, RunLifecycle, RunPrincipal};
use azami_formation::{EnrolledCreate, Run, TeamName};
use azami_protocol::azami::v1::{
    EnrolledTeamSummary, ReadPickerViewRequest, ReadPickerViewResponse, ReadRunStatusRequest,
    WorkerCreateSource,
};
use azami_storage::test_fixtures::{count_cold_snapshot_replays, seed_enrolled_worker};

#[tokio::test]
async fn sqlite_enrolled_summary_reads_only_the_selected_history() {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    check(database.url()).await;
    database.close().unwrap();
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL cluster"]
async fn postgres_enrolled_summary_reads_only_the_selected_history() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    check(database.url()).await;
}

async fn seed(fixture: &Fixture, id: &str, name: &str, owner: &str, node: &str) {
    fixture
        .seed_named_team(
            (id, name),
            owner,
            id,
            node,
            None,
            Some(EnrolledCreate {
                node_id: node.into(),
                pane_id: id.into(),
                intent_digest: [0; 32],
            }),
        )
        .await;
}

async fn read_summary(fixture: &Fixture, team: ReadRunStatusRequest) -> reqwest::Response {
    fixture
        .rpc("FormationService/ReadPickerView", "directory-worker")
        .body(
            encode_proto(&ReadPickerViewRequest {
                worker_create: Some(WorkerCreateSource {
                    pane_id: "a".into(),
                    session_id: "unseated".into(),
                    intent_digest: vec![0; 32],
                    ..Default::default()
                })
                .into(),
                enrolled_team_status: Some(team).into(),
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap()
}

async fn check(url: &str) {
    Fixture::with_database(url)
        .await
        .run(async |fixture| {
            let storage = &fixture.transport.storage;
            seed_enrolled_worker(
                storage,
                "other-node",
                &fixture.origin,
                &digest("other-node"),
            )
            .await
            .unwrap();
            let selected = RunId("run:start-abcd1234000000000000000000000001".into());
            let colliding = RunId("run:start-abcd1234000000000000000000000002".into());
            seed(fixture, &selected.0, "before", "operator", "node").await;
            seed(fixture, &colliding.0, "unrelated", "operator", "node").await;
            seed(fixture, "foreign", "foreign-only", "operator", "other-node").await;
            fixture
                .seed_named_team(
                    ("not-enrolled", "after"),
                    "different-owner",
                    "different-session",
                    "node",
                    None,
                    None,
                )
                .await;

            let operator = RunPrincipal::Operator {
                operator_id: "operator".into(),
            };
            fixture
                .transport
                .lifecycle
                .rename_team_with_entry(
                    &operator,
                    &azami_application::RunCommand {
                        run: &selected,
                        command_id: "rename-summary",
                        occurred_at: 2,
                    },
                    &TeamName::parse("after").unwrap(),
                    || Ok(()),
                    None,
                )
                .await
                .unwrap();

            let cold = Arc::new(Storage::connect(url).await.unwrap());
            let lifecycle = RunLifecycle::new(Arc::clone(&cold));
            let binding = SeatBinding {
                node_id: "node".into(),
                pane_id: "a".into(),
                session_id: "unseated".into(),
                window_id: None,
            };
            let digest = digest("directory-worker");
            let credential = (&*fixture.origin, &digest);
            let lookup = async |selector: Result<&RunId, &TeamName>| -> Option<Run> {
                lifecycle
                    .read_enrolled_team_summary(&binding, credential, selector, || Ok(()))
                    .await
                    .unwrap()
            };
            for (name, expected) in [
                ("before", None),
                ("foreign-only", None),
                ("after", Some(&selected)),
                ("abcd1234", None),
            ] {
                assert_eq!(
                    lookup(Err(&TeamName::parse_selector(name).unwrap()))
                        .await
                        .as_ref()
                        .map(Run::id),
                    expected
                );
            }
            for id in ["foreign", "not-enrolled"] {
                assert!(lookup(Ok(&RunId(id.into()))).await.is_none());
            }
            fixture
                .transport
                .lifecycle
                .end_with_entry(
                    &RunCommand {
                        run: &colliding,
                        command_id: "end-summary-collision",
                        occurred_at: 3,
                    },
                    &operator,
                    None,
                    None,
                )
                .await
                .unwrap();
            assert!(lookup(Ok(&colliding)).await.is_none());
            assert_eq!(
                lookup(Err(&TeamName::parse_selector("abcd1234").unwrap()))
                    .await
                    .unwrap()
                    .id(),
                &selected
            );

            seed(fixture, "same-reference", "abcd1234", "operator", "node").await;
            assert!(
                lookup(Err(&TeamName::parse_selector("abcd1234").unwrap()))
                    .await
                    .is_none()
            );
            assert_eq!(lookup(Ok(&selected)).await.unwrap().id(), &selected);

            fixture.observe(1, "unseated").await;
            let request = ReadRunStatusRequest {
                run_id: selected.0.clone(),
                ..Default::default()
            };
            let response = read_summary(fixture, request.clone())
                .await
                .error_for_status()
                .unwrap();
            let response: ReadPickerViewResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            let summary: EnrolledTeamSummary = response.enrolled_team_status.into_option().unwrap();
            assert_eq!(summary.team_id, selected.0);
            assert_eq!(summary.team_name, "after");
            fixture.observe(2, "changed").await;
            assert_ne!(
                read_summary(fixture, request.clone()).await.status(),
                reqwest::StatusCode::OK
            );

            // Keep an unrelated active Team in the authenticated Node's directory.
            fixture.seed_node_team("extra").await;
            azami_storage::test_fixtures::seed_message_history(
                storage,
                &RunId("extra".into()),
                &MemberId("leader".into()),
                2,
            )
            .await
            .unwrap();
            let fresh = Arc::new(Storage::connect(url).await.unwrap());
            let lifecycle = RunLifecycle::new(Arc::clone(&fresh));
            let (run, history) = count_cold_snapshot_replays(lifecycle.read_enrolled_team_summary(
                &binding,
                credential,
                Ok(&selected),
                || Ok(()),
            ))
            .await;
            assert_eq!(run.unwrap().unwrap().id(), &selected);
            assert_eq!(
                lifecycle
                    .read_enrolled_team_summary(&binding, credential, Ok(&selected), || Err(
                        LedgerError::MemberObservationUnavailable
                    ))
                    .await
                    .unwrap_err(),
                LedgerError::MemberObservationUnavailable,
            );
            storage.revoke_worker_registration("node").await.unwrap();
            assert!(matches!(
                lifecycle
                    .read_enrolled_team_summary(&binding, credential, Ok(&selected), || panic!(
                        "revoked credentials cannot reach confirmation"
                    ))
                    .await,
                Err(LedgerError::WorkerCredentialRejected)
            ));
            azami_storage::test_fixtures::close_pool(&fresh).await;
            azami_storage::test_fixtures::close_pool(&cold).await;
            assert_eq!(
                history,
                (1, 3),
                "only the selected Team's start, seat and rename are replayed"
            );
        })
        .await;
}
