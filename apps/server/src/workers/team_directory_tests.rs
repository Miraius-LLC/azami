use super::*;
use azami_application::{InitialSeating, SeatingCommand};
use azami_formation::{
    FormationDefinition, RoleId, RunStart, SeatBinding, SeatingActor, SeatingChange,
};
use azami_protocol::azami::v1::{
    ListActiveTeamsRequest, ListActiveTeamsResponse, MemberCredentialRevision, ObservationSnapshot,
    ObservedPane, ObservedSession, ReportObservationsRequest, WorkerResources,
    report_observations_request,
};
use connectrpc::codec::{decode_proto, encode_proto};

mod delivery_recovery;
mod derived_team;
mod direct_delivery;
mod enrolled_summary;
mod observe_reply;
mod receiver_queue;
mod seat_moves;
mod seat_takeover;
mod window_seating;

struct Fixture {
    transport: Arc<WorkerTransport>,
    origin: String,
    http: reqwest::Client,
    server: Option<tokio::task::JoinHandle<()>>,
    phase: watch::Sender<crate::ServerPhase>,
    active: Arc<tokio::sync::RwLock<()>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            server.abort();
        }
    }
}

impl Fixture {
    async fn sqlite(check: impl AsyncFnOnce(&mut Self)) {
        Self::sqlite_with_worker_lease(Duration::from_secs(30), check).await;
    }

    async fn sqlite_with_worker_lease(lease: Duration, check: impl AsyncFnOnce(&mut Self)) {
        let database = azami_storage::test_fixtures::SqliteFixture::new()
            .await
            .unwrap();
        Self::start_with_worker_lease(database.url(), None, None, true, lease)
            .await
            .run(check)
            .await;
        database.close().expect("remove the closed SQLite fixture");
    }

    async fn run(mut self, check: impl AsyncFnOnce(&mut Self)) {
        use futures_util::FutureExt as _;

        // Keep large scenario futures off the native test thread's stack.
        // Scenarios wait for signals, so one distant limit turns a missing signal into a failure.
        let scenario = async {
            tokio::time::timeout(
                std::time::Duration::from_secs(120),
                Box::pin(check(&mut self)),
            )
            .await
            .expect("the scenario stopped before its next signal");
        };
        let result = std::panic::AssertUnwindSafe(scenario).catch_unwind().await;
        if self.server.is_some() {
            Self::stop_http(&mut self.server).await;
        }
        azami_storage::test_fixtures::close_pool(&self.transport.storage).await;
        if let Err(payload) = result {
            std::panic::resume_unwind(payload);
        }
    }

    async fn observe_and_wait_for_direct_dispatch(&self, observation: impl Future<Output = ()>) {
        let (_, dispatch) = self.transport.connections.direct_gate("node").unwrap();
        let (reached, waiting) = tokio::sync::oneshot::channel();
        *self
            .transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(reached);
        tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(observation, async {
                waiting.await.unwrap().send(()).unwrap();
                let _completed = dispatch.lock().await;
            });
        })
        .await
        .expect("the observation and its dispatch must finish");
    }

    async fn stop_http(server: &mut Option<tokio::task::JoinHandle<()>>) {
        let server = server.take().expect("fixture server is running");
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }

    async fn with_database(url: &str) -> Self {
        Self::with_notice_renderer(url, None).await
    }

    async fn with_notice_renderer(
        url: &str,
        renderer: Option<crate::WindowTaskNoticeRenderer>,
    ) -> Self {
        Self::with_renderers(url, renderer, None).await
    }

    async fn with_renderers(
        url: &str,
        renderer: Option<crate::WindowTaskNoticeRenderer>,
        formation: Option<crate::FormationNoticeRenderer>,
    ) -> Self {
        Self::start(url, renderer, formation, true).await
    }

    async fn start(
        url: &str,
        renderer: Option<crate::WindowTaskNoticeRenderer>,
        formation: Option<crate::FormationNoticeRenderer>,
        enroll: bool,
    ) -> Self {
        Self::start_with_worker_lease(url, renderer, formation, enroll, Duration::from_secs(30))
            .await
    }

    async fn start_with_worker_lease(
        url: &str,
        renderer: Option<crate::WindowTaskNoticeRenderer>,
        formation: Option<crate::FormationNoticeRenderer>,
        enroll: bool,
        lease: Duration,
    ) -> Self {
        let storage = Arc::new(Storage::connect(url).await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let reader = Arc::new(storage.register_ledger_reader().await.unwrap());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        if enroll {
            azami_storage::test_fixtures::seed_enrolled_worker(
                &storage,
                "node",
                &origin,
                &digest("directory-worker"),
            )
            .await
            .unwrap();
        }
        let transport = Arc::new(
            WorkerTransport::new(
                storage,
                lease,
                ServerCredentialLifetimes::resolve(None).unwrap(),
            )
            .with_window_task_notice_renderer(renderer)
            .with_formation_notice_renderer(formation),
        );
        transport.connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let (phase, view) = watch::channel(crate::ServerPhase::Ready);
        let active = Arc::new(tokio::sync::RwLock::new(()));
        let router = crate::api_router(
            Arc::clone(&transport),
            false,
            crate::ApiAdmission {
                reader: Arc::clone(&reader),
                phase: view,
                active: Arc::clone(&active),
            },
        );
        let server = tokio::spawn(async move {
            tokio::select! {
                result = axum::serve(listener, router) => result.unwrap(),
                result = crate::renew_ledger_reader(&reader) => result.expect("renew the fixture's Ledger reader"),
            }
        });
        Self {
            transport,
            origin,
            http: Self::http_client(),
            server: Some(server),
            phase,
            active,
        }
    }

    fn http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
    }

    fn rpc(&self, method: &str, bearer: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/azami.v1.{method}", self.origin))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    }

    async fn seed(&self, id: &str, owner: &str) {
        self.seed_at_session(id, owner, id).await;
    }

    async fn seed_at_session(&self, id: &str, owner: &str, session: &str) {
        self.seed_team(id, owner, session, "node", None, None).await;
    }

    async fn seed_node_team(&self, id: &str) {
        self.seed_team(
            id,
            "operator",
            id,
            "node",
            None,
            Some(azami_formation::EnrolledCreate {
                node_id: "node".into(),
                pane_id: id.into(),
                intent_digest: [0; 32],
            }),
        )
        .await;
    }

    async fn seed_team(
        &self,
        id: &str,
        owner: &str,
        session: &str,
        node: &str,
        window: Option<&str>,
        enrolled_create: Option<azami_formation::EnrolledCreate>,
    ) {
        self.seed_named_team((id, id), owner, session, node, window, enrolled_create)
            .await;
    }

    async fn seed_named_team(
        &self,
        (id, name): (&str, &str),
        owner: &str,
        session: &str,
        node: &str,
        window: Option<&str>,
        enrolled_create: Option<azami_formation::EnrolledCreate>,
    ) {
        let run = RunId(id.into());
        let actor = if enrolled_create.is_some() {
            SeatingActor::EnrolledWorker {
                node_id: node.into(),
            }
        } else {
            SeatingActor::Operator {
                operator_id: owner.into(),
            }
        };
        let command = SeatingCommand {
            run: &run,
            command_id: &format!("start-{id}"),
            occurred_at: 1,
            actor: &actor,
        };
        let initial = InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
                )
                .unwrap(),
                definition_digest: "fixture".into(),
                azami_version: "test".into(),
                policy_version: "1".into(),
                enrolled_create,
            },
            operator_id: owner.into(),
            communication_tag: None,
            source_run: None,
            seats: vec![SeatingChange::Add {
                role: RoleId("lead".into()),
                member: MemberId("leader".into()),
                binding: SeatBinding {
                    window_id: window.map(str::to_owned),
                    node_id: node.into(),
                    pane_id: id.into(),
                    session_id: session.into(),
                },
            }],
        };
        let lifecycle = &self.transport.lifecycle;
        if matches!(actor, SeatingActor::EnrolledWorker { .. }) {
            lifecycle
                .start_enrolled(
                    &command,
                    initial,
                    azami_formation::TeamName::parse(name).unwrap(),
                    (
                        &self.origin,
                        &digest(if node == "node" {
                            "directory-worker"
                        } else {
                            node
                        }),
                    ),
                    async { Ok(((), false, None)) },
                    None,
                )
                .await
                .unwrap();
        } else if id != name {
            lifecycle
                .start_named_with_admission(
                    &command,
                    initial,
                    azami_formation::TeamName::parse(name).unwrap(),
                    None,
                    azami_storage::SeatingAdmission::new(|_| true),
                )
                .await
                .unwrap();
        } else {
            lifecycle
                .start_with_seating(&command, initial, |_| true)
                .await
                .unwrap();
        }
    }

    /// The current coordinator seat of a seeded Team, as the credential verifier would resolve it.
    async fn coordinator_for(&self, id: &str) -> RunPrincipal {
        let run = RunId(id.into());
        let projection = self
            .transport
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap();
        let role = projection.start_facts().definition.coordinator.clone();
        let member = projection.occupant(&role).unwrap().clone();
        let binding = projection.seat_binding(&member).unwrap().clone();
        RunPrincipal {
            run,
            member,
            role,
            binding,
            placement_event: None,
        }
    }

    async fn credential(&self, member: &str, session: &str) -> String {
        self.credential_for("a", member, "a", session).await
    }

    async fn credential_for(&self, team: &str, member: &str, pane: &str, session: &str) -> String {
        let binding = MemberCredentialBinding {
            run_id: team.into(),
            member_id: member.into(),
            pane_id: pane.into(),
            session_id: session.into(),
            ..Default::default()
        };
        let prepared = self
            .rpc("WorkerService/PrepareMemberCredential", "directory-worker")
            .body(encode_proto(&binding).unwrap())
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let proof = prepared.headers()[MEMBER_PREPARATION_HEADER].clone();
        let revision: MemberCredentialRevision =
            decode_proto(&prepared.bytes().await.unwrap()).unwrap();
        let response = self
            .rpc("WorkerService/ExchangeMemberCredential", "directory-worker")
            .header(MEMBER_PREPARATION_HEADER, proof)
            .body(
                encode_proto(&ExchangeMemberCredentialRequest {
                    binding: binding.into(),
                    revision: revision.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        response.headers()[MEMBER_CREDENTIAL_HEADER]
            .to_str()
            .unwrap()
            .to_owned()
    }

    async fn observe(&self, sequence: u64, session: &str) {
        self.observe_with_continuity(sequence, session, false).await;
    }

    async fn observe_with_continuity(&self, sequence: u64, session: &str, continuity_only: bool) {
        self.observe_generation("generation", sequence, session, continuity_only)
            .await;
    }

    async fn observe_generation(
        &self,
        generation: &str,
        sequence: u64,
        session: &str,
        continuity_only: bool,
    ) {
        let response = self
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                session: ObservedSession {
                                    session_id: session.into(),
                                    continuity_only,
                                    ..Default::default()
                                }
                                .into(),
                                ..Default::default()
                            }],
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        assert!(
            response.error_for_status_ref().is_ok(),
            "ReportObservations generation {generation} sequence {sequence}: HTTP {}: {}",
            response.status(),
            response.text().await.unwrap_or_default()
        );
    }

    async fn page(&self, bearer: &str, token: &str) -> reqwest::Response {
        self.rpc("FormationService/ListActiveTeams", bearer)
            .body(
                encode_proto(&ListActiveTeamsRequest {
                    page_size: 1,
                    page_token: token.into(),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    }

    async fn pages(&self, bearer: &str) -> Vec<ListActiveTeamsResponse> {
        let mut pages = Vec::new();
        let mut token = String::new();
        for _ in 0..10 {
            let response = self.page(bearer, &token).await.error_for_status().unwrap();
            let page: ListActiveTeamsResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            token.clone_from(&page.next_page_token);
            pages.push(page);
            if token.is_empty() {
                return pages;
            }
        }
        panic!("directory pagination did not terminate");
    }
}

#[tokio::test]
async fn warm_member_recipients_do_not_read_the_full_team_history() {
    use azami_protocol::azami::v1::ReadRunStatusRequest;
    use azami_storage::{
        ActiveMemberSeat, MemberEntryAccess, MemberPlacement, MemberReadScope,
        test_fixtures::{count_cold_snapshot_replays, count_run_event_reads},
    };

    Fixture::sqlite(async |fixture| {
        fixture.seed("a", "operator").await;
        let transport = &fixture.transport;
        let run = RunId("a".into());
        let member = MemberId("leader".into());
        let role = RoleId("lead".into());
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: "a".into(),
            session_id: "a".into(),
            window_id: None,
        };
        let (_, _, event_id) = transport
            .storage
            .read_member_placement_snapshot(&run, &member)
            .await
            .unwrap()
            .unwrap();
        let placement = MemberPlacement {
            seat: ActiveMemberSeat {
                run: run.clone(),
                team_name: None,
                member: member.clone(),
                role: role.clone(),
            },
            event_id,
            ended: false,
            inferred_task: None,
        };
        let principal = RunPrincipal {
            run: run.clone(),
            member,
            role,
            binding: binding.clone(),
            placement_event: None,
        };
        let credential = digest("directory-worker");
        let read = || {
            crate::formation_reads::read_status_with_entry(
                &transport.lifecycle,
                &transport.connections,
                &principal,
                ReadRunStatusRequest {
                    run_id: run.0.clone(),
                    message_recipients_only: true,
                    ..Default::default()
                },
                Some(MemberReadScope {
                    placement: &placement,
                    binding: &binding,
                    credential: (&fixture.origin, &credential),
                    confirm_live: &|| Ok(()),
                    proof_access: Some(MemberEntryAccess::SharedReadSnapshot),
                }),
            )
        };
        let ((response, cold_reads), full_reads) =
            count_run_event_reads(count_cold_snapshot_replays(read())).await;
        let response = response.unwrap().body;
        let recipients = response.message_recipients.as_option().unwrap();
        assert_eq!(recipients.member_ids, ["leader"]);
        assert_eq!(recipients.recipients[0].role_id, "lead");
        assert_eq!(full_reads, (0, 0));
        assert_eq!(cold_reads, (0, 0));
    })
    .await;
}

#[tokio::test]
async fn status_and_member_list_require_a_fresh_proof_during_worker_replacement() {
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            ExecuteFormationEntryRequest, ExecuteFormationEntryResponse,
            PrepareFormationEntryRequest, ReadRunStatusRequest,
            execute_formation_entry_request::Command, execute_formation_entry_response::Result,
        },
        formation_entry::Intent,
    };

    for (intent, team) in [
        (Intent::TeamShow, ""),
        (Intent::TeamShow, "a"),
        (Intent::MemberShow, ""),
        (Intent::MemberShow, "a"),
        (Intent::MemberList, ""),
        (Intent::MemberList, "a"),
    ] {
        let recipients_only = matches!(intent, Intent::MemberList) && !team.is_empty();
        Fixture::sqlite(async |fixture| {
            fixture.seed("a", "operator").await;
            fixture.observe(1, "a").await;

            let prepare = || async {
                fixture
                    .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                    .body(
                        encode_proto(&PrepareFormationEntryRequest {
                            version: 1,
                            route: i32::from(intent.route() as u8).into(),
                            team_id: team.into(),
                            pane_id: "a".into(),
                            session_id: "a".into(),
                            payload_digest: intent.payload_digest().to_vec(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            let execute = |proof: reqwest::header::HeaderValue| async {
                fixture
                    .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
                    .header(FORMATION_PREPARATION_HEADER, proof)
                    .body(
                        encode_proto(&ExecuteFormationEntryRequest {
                            command: Some(Command::from(ReadRunStatusRequest {
                                run_id: team.into(),
                                message_recipients_only: recipients_only,
                                ..Default::default()
                            })),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            let proof = |response: reqwest::Response| {
                response.error_for_status().unwrap().headers()[FORMATION_PREPARATION_HEADER].clone()
            };
            let during_gap = proof(prepare().await);
            let after_snapshot = proof(prepare().await);

            let connections = &fixture.transport.connections;
            connections.request_disconnect("node", "generation");
            connections.connect(
                "node",
                "replacement",
                WorkerResources::default(),
                vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
            );
            for unavailable in [prepare().await, execute(during_gap.clone()).await] {
                assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
                let error: serde_json::Value =
                    serde_json::from_slice(&unavailable.bytes().await.unwrap()).unwrap();
                assert_eq!(error["message"], MEMBER_OBSERVATION_UNAVAILABLE);
            }
            assert_eq!(execute(during_gap).await.status(), StatusCode::FORBIDDEN);

            fixture
                .observe_generation("replacement", 1, "a", false)
                .await;
            let unavailable = execute(after_snapshot).await;
            assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
            let error: serde_json::Value =
                serde_json::from_slice(&unavailable.bytes().await.unwrap()).unwrap();
            assert_eq!(error["message"], MEMBER_OBSERVATION_UNAVAILABLE);

            let response = execute(proof(prepare().await))
                .await
                .error_for_status()
                .unwrap();
            let response: ExecuteFormationEntryResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            let Some(Result::Statuses(statuses)) = response.result else {
                panic!("expected a Team view from the current generation");
            };
            assert_eq!(statuses.contexts.len(), 1);
            assert_eq!(statuses.contexts[0].run_id, "a");
            if recipients_only {
                assert_eq!(
                    statuses.contexts[0].message_recipients.member_ids,
                    ["leader"]
                );
            } else {
                let overview = statuses.contexts[0].member_overview.as_option().unwrap();
                assert_eq!(overview.members[0].member_id, "leader");
            }

            let before_mismatch = proof(prepare().await);
            fixture
                .observe_generation("replacement", 2, "another-session", false)
                .await;
            assert_eq!(
                execute(before_mismatch).await.status(),
                StatusCode::FORBIDDEN
            );
            assert_eq!(prepare().await.status(), StatusCode::FORBIDDEN);
        })
        .await;
    }
}

#[tokio::test]
async fn team_directory_rejects_replaced_coordinator_credential_and_cursor() {
    Fixture::sqlite(async |fixture| {
        fixture.seed("a", "operator").await;
        fixture.seed_node_team("c").await;
        fixture.observe(1, "a").await;
        let old = fixture.credential("leader", "a").await;
        let first: ListActiveTeamsResponse = decode_proto(
            &fixture
                .page(&old, "")
                .await
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(!first.next_page_token.is_empty());
        let run = RunId("a".into());
        let actor = SeatingActor::Operator {
            operator_id: "operator".into(),
        };
        let changes = [
            SeatingChange::Vacate {
                role: RoleId("lead".into()),
                member: MemberId("leader".into()),
            },
            SeatingChange::Add {
                role: RoleId("lead".into()),
                member: MemberId("replacement".into()),
                binding: SeatBinding {
                    window_id: None,
                    node_id: "node".into(),
                    pane_id: "a".into(),
                    session_id: "new-session".into(),
                },
            },
        ];
        let revision = fixture
            .transport
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap()
            .seating_revision(&changes);
        fixture
            .transport
            .lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &run,
                    command_id: "replace",
                    occurred_at: 2,
                    actor: &actor,
                },
                &revision,
                &changes,
                |_| true,
            )
            .await
            .unwrap();
        for token in ["", first.next_page_token.as_str()] {
            assert_eq!(
                fixture.page(&old, token).await.status(),
                StatusCode::UNAUTHORIZED
            );
        }
        fixture.observe(2, "new-session").await;
        let current = fixture.credential("replacement", "new-session").await;
        assert_eq!(
            fixture
                .page(&current, &first.next_page_token)
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
        let pages = fixture.pages(&current).await;
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].teams[0].team_id, "a");
        assert_eq!(pages[1].teams[0].team_id, "c");
        assert_ne!(pages[0].next_page_token, first.next_page_token);
    })
    .await;
}

#[tokio::test]
async fn team_directory_foreign_teams_do_not_change_page_counts_or_tokens() {
    Fixture::sqlite(async |fixture| {
        fixture.seed_node_team("a").await;
        fixture
            .seed_team("c", "operator", "c", "remote-node", None, None)
            .await;
        fixture.seed_node_team("e").await;
        fixture.observe(1, "a").await;
        let member = fixture.credential("leader", "a").await;
        let before = fixture.pages(&member).await;
        assert_eq!(before.len(), 3);
        assert!(before.iter().all(|page| page.teams.len() == 1));
        assert_eq!(
            before
                .iter()
                .map(|page| page.teams[0].team_id.as_str())
                .collect::<Vec<_>>(),
            ["a", "c", "e"]
        );
        // Insert foreign rows between, before and after authorized rows.
        for prefix in ["0", "b", "d", "z"] {
            fixture
                .seed(&format!("{prefix}1"), "foreign-operator")
                .await;
        }
        assert_eq!(fixture.pages(&member).await, before);
        let continuation: ListActiveTeamsResponse = decode_proto(
            &fixture
                .page(&member, &before[0].next_page_token)
                .await
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(continuation, before[1]);
    })
    .await;
}

#[tokio::test]
async fn message_lookup_distinguishes_missing_submission_and_discarded_replies() {
    use azami_formation::RunTransition;
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            ExecuteFormationEntryRequest, ExecuteFormationEntryResponse, LookupTeamMessage,
            PrepareFormationEntryRequest, PrepareFormationEntryResponse, PrepareTeamMessage,
            ReadTeamMessage, SubmitTeamMessage, TeamMessageRequest,
            execute_formation_entry_request::Command,
            execute_formation_entry_response::Result as EntryResult,
            prepare_team_message::Destination, team_message_request::Action,
            team_message_response::Result as Outcome,
        },
        formation_entry::Intent,
    };
    use sha2::{Digest as _, Sha256};

    let log = tempfile::NamedTempFile::new().unwrap();
    let _every_thread = super::tests::keep_log_statements_enabled();
    let _capture = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::sync::Mutex::new(log.reopen().unwrap()))
            .finish(),
    );

    Fixture::sqlite(async |fixture| {
        fixture.observe(1, "a").await;
        fixture.seed("a", "owner").await;
        let prepare = async |intent: Intent<'_>, draft: Option<PrepareTeamMessage>, known: &str| {
            let response = fixture
                .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                .body(
                    encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        team_id: "a".into(),
                        pane_id: "a".into(),
                        session_id: "a".into(),
                        command_id: known.into(),
                        message_write: draft.into(),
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
            let proof = response.headers()[FORMATION_PREPARATION_HEADER].clone();
            let body: PrepareFormationEntryResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            (proof, body.message_command_id)
        };
        let execute = async |proof, command| {
            fixture
                .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
                .header(FORMATION_PREPARATION_HEADER, proof)
                .body(
                    encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(command),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let read = async |action| {
            let request = TeamMessageRequest {
                action: Some(action),
                ..Default::default()
            };
            let (proof, _) = prepare(Intent::MessageRead(&request), None, "").await;
            execute(proof, Command::ReadMessage(Box::new(request))).await
        };
        let prepare_send = async |body: &str, id: &str| {
            let digest: [u8; 32] = Sha256::digest(body).into();
            let draft = PrepareTeamMessage {
                destination: id.is_empty().then_some(Destination::OwnCoordinator(true)),
                body_sha256: digest.to_vec(),
                ..Default::default()
            };
            prepare(Intent::MessageWrite(digest), Some(draft), id).await
        };
        let lookup = async |id: &str| {
            read(Action::Lookup(Box::new(LookupTeamMessage {
                command_id: id.into(),
                ..Default::default()
            })))
            .await
        };
        let submit = async |proof, id: &str, body: &str| {
            execute(
                proof,
                Command::SubmitMessage(Box::new(SubmitTeamMessage {
                    command_id: id.into(),
                    body: body.as_bytes().to_vec(),
                    ..Default::default()
                })),
            )
            .await
        };
        let outcome = async |reply: reqwest::Response| {
            let execute: ExecuteFormationEntryResponse =
                decode_proto(&reply.error_for_status().unwrap().bytes().await.unwrap()).unwrap();
            let Some(EntryResult::Message(message)) = execute.result else {
                panic!("expected a Message outcome");
            };
            message.result.unwrap()
        };

        let marker = "C03-private-body-marker";
        let oversized = marker.repeat(1024);
        let (proof, id) = prepare_send(&oversized, "").await;
        let reply = submit(proof, &id, &oversized).await;
        assert_eq!(reply.status(), StatusCode::BAD_REQUEST);
        let json = reply.text().await.unwrap();
        assert!(!json.contains(marker), "Server echoed a rejected body");
        let rejection: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(rejection["message"], "message_body_too_large");

        let text = "A synthetic private question";
        let (proof, id) = prepare_send(text, "").await;
        assert!(matches!(
            outcome(lookup(&id).await).await,
            Outcome::Pending(_)
        ));
        let (renewed, renewed_id) = prepare_send(text, &id).await;
        assert_eq!(renewed_id, id);

        // Both proofs cover the same pending send. Discard both replies before lookup.
        let (one, two) = tokio::join!(submit(proof, &id, text), submit(renewed, &id, text));
        assert!(one.status().is_success() || two.status().is_success());
        for reply in [one, two] {
            // SQLite may reject one competing acquisition before it executes.
            assert!(
                reply.status().is_success()
                    || reply.status() == reqwest::StatusCode::SERVICE_UNAVAILABLE
            );
        }
        let Outcome::Recorded(recorded) = outcome(lookup(&id).await).await else {
            panic!("lookup did not recover the committed Message");
        };
        assert_eq!(recorded.message_id, format!("message:{id}"));
        let rows = fixture
            .transport
            .storage
            .read_run_events(&RunId("a".into()))
            .await
            .unwrap();
        let count = |keep: fn(&RunTransition) -> bool| {
            rows.iter()
                .filter(|row| keep(&row.entry.event.transition))
                .count()
        };
        assert_eq!(
            count(|transition| matches!(transition, RunTransition::RecordMessage { .. })),
            1
        );
        assert_eq!(
            count(|transition| matches!(transition, RunTransition::RegisterMessageNotice { .. })),
            1
        );

        // A definitive refusal seals the pending row before the reply, even if the caller loses it.
        let rejected = "Bearer aSyntheticFixtureValue123456";
        let (proof, id) = prepare_send(rejected, "").await;
        let response = submit(proof, &id, rejected).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let json = response.text().await.unwrap();
        assert!(!json.contains("aSyntheticFixtureValue123456"));
        let rejection: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(rejection["message"], "ledger_contains_secret");
        let response = lookup(&id).await;
        assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
        let refusal: serde_json::Value =
            serde_json::from_str(&response.text().await.unwrap()).unwrap();
        assert_eq!(refusal["code"], "failed_precondition");
        assert_eq!(refusal["message"], "message_not_recorded");

        // Failed one-shot reads must release the shared proof slot. Use alternating
        // actions and more requests than the production capacity.
        let mut last_heartbeat = tokio::time::Instant::now();
        for index in 0..1025 {
            if index == 0 || last_heartbeat.elapsed() >= Duration::from_secs(5) {
                fixture
                    .transport
                    .connections
                    .renew("node", "generation")
                    .unwrap();
                last_heartbeat = tokio::time::Instant::now();
            }
            let (action, reason) = if index % 2 == 0 {
                (
                    Action::Lookup(Box::new(LookupTeamMessage {
                        command_id: "missing-command".into(),
                        ..Default::default()
                    })),
                    "message_outcome_unavailable",
                )
            } else {
                (
                    Action::Read(Box::new(ReadTeamMessage {
                        message_id: "message:missing".into(),
                        ..Default::default()
                    })),
                    "message_not_found",
                )
            };
            let response = read(action).await;
            let refusal: serde_json::Value =
                serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(refusal["message"], reason, "failed read {index}");
        }

        let Outcome::Page(page) = outcome(read(Action::Read(Box::default())).await).await else {
            panic!("expected the original mailbox");
        };
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.messages[0].body.as_deref(), Some(text));
        assert_eq!(page.messages[0].receipt.message_id, recorded.message_id);
        assert!(!format!("{page:?}").contains(text));

        fixture.observe_with_continuity(2, "a", true).await;
        let text = "A separate notice while the input socket is unavailable";
        let (proof, id) = prepare_send(text, "").await;
        for reply in [submit(proof, &id, text).await, lookup(&id).await] {
            let Outcome::Recorded(receipt) = outcome(reply).await else {
                panic!("the Message was not recorded");
            };
            assert_eq!(receipt.notice_state, "observation_unavailable");
        }
    })
    .await;
    let output = std::fs::read_to_string(log.path()).unwrap();
    assert!(!output.is_empty(), "the Server log capture is empty");
    for marker in ["C03-private-body-marker", "aSyntheticFixtureValue123456"] {
        assert!(!output.contains(marker), "Server logged a rejected body");
    }
}

#[tokio::test]
async fn named_message_with_no_source_seat_reports_the_missing_seat() {
    use azami_protocol::{
        azami::v1::{
            PrepareFormationEntryRequest, PrepareTeamMessage, prepare_team_message::Destination,
        },
        formation_entry::Intent,
    };

    Fixture::sqlite(async |fixture| {
        fixture.seed_node_team("a").await;
        let target = "coordinator";
        fixture.seed_node_team(target).await;
        fixture.observe(1, "a").await;
        let digest = [1_u8; 32];
        let intent = Intent::MessageWrite(digest);
        let prepare = async |session: &str, team: &str| {
            fixture
                .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                .body(
                    encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        team_name: Some(team.into()),
                        pane_id: "a".into(),
                        session_id: session.into(),
                        payload_digest: intent.payload_digest().to_vec(),
                        message_write: Some(PrepareTeamMessage {
                            destination: Some(Destination::CoordinatorTeamName(target.into())),
                            body_sha256: digest.to_vec(),
                            ..Default::default()
                        })
                        .into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        assert!(prepare("a", "a").await.status().is_success());
        let wrong_name = prepare("a", "missing").await;
        assert_eq!(wrong_name.status().as_u16(), 400);
        let body: serde_json::Value =
            serde_json::from_slice(&wrong_name.bytes().await.unwrap()).unwrap();
        assert_eq!(body["message"], "team_name_not_found");

        fixture.observe(2, "other").await;
        let unseated = prepare("other", "a").await;
        let status = unseated.status().as_u16();
        let body: serde_json::Value =
            serde_json::from_slice(&unseated.bytes().await.unwrap()).unwrap();
        assert_eq!(body["message"], "message_source_seat_required");
        assert_eq!(status, 403);
    })
    .await;
}

#[tokio::test]
async fn seated_formation_entries_distinguish_unpublished_and_conflicting_callers() {
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER, MEMBER_OBSERVATION_UNAVAILABLE,
        azami::v1::{
            ExecuteFormationEntryRequest, PrepareFormationEntryRequest, PrepareTeamMessage,
            ReadInboxRequest, ReadRunStatusRequest, execute_formation_entry_request::Command,
            prepare_team_message::Destination,
        },
        formation_entry::{Intent, Route},
    };

    Fixture::sqlite(async |fixture| {
        fixture.seed_node_team("a").await;
        fixture.observe(1, "a").await;
        let prepare = async |route: Route, (team_id, name): (&str, Option<&str>), session: &str| {
            let message = [1; 32];
            fixture
                .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                .body(
                    encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(route as u8).into(),
                        team_id: team_id.into(),
                        team_name: name.map(str::to_owned),
                        pane_id: "a".into(),
                        session_id: session.into(),
                        target_ids: if route == Route::TaskCreate {
                            vec!["leader".into()]
                        } else {
                            vec![]
                        },
                        command_id: if route == Route::TaskCreate {
                            "create".into()
                        } else {
                            String::new()
                        },
                        payload_digest: if route == Route::MessageWrite {
                            Intent::MessageWrite(message)
                                .payload_digest()
                                .to_vec()
                        } else if route == Route::TaskList {
                            Intent::TaskList { cursor: None, open_only: false }.payload_digest().to_vec()
                        } else {
                            vec![0; 32]
                        },
                        message_write: (route == Route::MessageWrite)
                            .then(|| PrepareTeamMessage {
                                destination: Some(Destination::OwnCoordinator(true)),
                                body_sha256: message.to_vec(),
                                ..Default::default()
                            })
                            .into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };
        let routes = [
            Route::MemberShow,
            Route::TaskList,
            Route::TaskCreate,
            Route::MessageWrite,
            Route::MessageSent,
        ];
        let mut proofs = Vec::new();
        for route in routes {
            let response = prepare(route, ("a", None), "a").await;
                    if let Some(command) = match route {
                Route::MemberShow => Some(Command::Show(Box::new(ReadRunStatusRequest { run_id: "a".into(), ..Default::default() }))),
                Route::TaskList => Some(Command::ListTasks(Box::new(ReadInboxRequest { run_id: "a".into(), ..Default::default() }))),
                _ => None,
            } {
                proofs.push((route, response.headers()[FORMATION_PREPARATION_HEADER].clone(), command));
            }
            assert_eq!(
                response.status().as_u16(),
                200,
                "{route:?}: {}",
                response.text().await.unwrap()
            );
        }
        fixture
            .transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 2,
                    report: Some(report_observations_request::Report::PaneRemovedId("a".into())),
                    ..Default::default()
                },
            )
            .unwrap();
        let mut refusals = Vec::new();
        for route in routes {
            let response = prepare(route, ("a", None), "a").await;
            assert!(
                !response
                    .headers()
                    .contains_key(FORMATION_PREPARATION_HEADER)
            );
            refusals.push((
                route,
                response.status().as_u16(),
                serde_json::from_str::<serde_json::Value>(&response.text().await.unwrap()).unwrap()["message"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            ));
        }
        for route in [Route::MessageWrite, Route::MessageSent] {
            let response = prepare(route, ("", Some("a")), "a").await;
            assert_eq!(response.status().as_u16(), 503, "{route:?}");
        }
        let mut message_refusals = Vec::new();
        for team in ["a", "missing"] {
            let response = prepare(Route::MessageSent, (team, None), "a").await;
            assert!(!response.headers().contains_key(FORMATION_PREPARATION_HEADER));
            let status = response.status().as_u16();
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            message_refusals.push((status, body["message"].as_str().unwrap().to_owned()));
        }
        let mut execute_refusals = Vec::new();
        for (route, proof, command) in proofs {
            let response = fixture.rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
                .header(FORMATION_PREPARATION_HEADER, proof)
                .body(encode_proto(&ExecuteFormationEntryRequest { command: Some(command), ..Default::default() }).unwrap())
                .send().await.unwrap();
            let code = response.status().as_u16();
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            execute_refusals.push((route, code, body["message"].as_str().unwrap().to_owned()));
        }
        assert_eq!(
            (refusals, execute_refusals),
            (
                routes.map(|route| (route, 503, MEMBER_OBSERVATION_UNAVAILABLE.to_owned())).to_vec(),
                [Route::MemberShow, Route::TaskList].map(|route| (route, 503, MEMBER_OBSERVATION_UNAVAILABLE.to_owned())).to_vec(),
            )
        );
        fixture.observe(3, "a").await;
        for route in routes {
            assert_eq!(
                prepare(route, ("a", None), "a").await.status().as_u16(),
                200,
                "{route:?}"
            );
        }
        let response = prepare(Route::MemberShow, ("", Some("missing")), "a").await;
        assert_eq!(response.status().as_u16(), 400);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&response.text().await.unwrap()).unwrap()["message"],
            "team_name_not_found"
        );
        for route in [Route::MessageWrite, Route::MessageSent] {
            assert_eq!(prepare(route, ("", Some("a")), "a").await.status().as_u16(), 200);
            let response = prepare(route, ("", Some("missing")), "a").await;
            assert_eq!(response.status().as_u16(), 400);
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(body["message"], "team_name_not_found", "{route:?}");
        }
        fixture.observe(4, "other").await;
        for route in routes {
            let response = prepare(route, ("a", None), "a").await;
            assert_eq!(response.status().as_u16(), 403, "{route:?}");
            assert!(
                !response
                    .headers()
                    .contains_key(FORMATION_PREPARATION_HEADER)
            );
        }
        let mut write_refusals = Vec::new();
        for name in ["a", "missing"] {
            let response = prepare(Route::MessageWrite, ("", Some(name)), "a").await;
            assert!(!response.headers().contains_key(FORMATION_PREPARATION_HEADER));
            let status = response.status().as_u16();
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            write_refusals.push((status, body["message"].as_str().unwrap().to_owned()));
        }
        assert_eq!(
            (message_refusals, write_refusals),
            (
                vec![(503, MEMBER_OBSERVATION_UNAVAILABLE.to_owned()); 2],
                vec![(403, "Member binding is no longer current".to_owned()); 2],
            )
        );
        for route in [Route::TaskList, Route::TaskCreate] {
            let response = prepare(route, ("", Some("a")), "other").await;
            assert_eq!(response.status().as_u16(), 400, "{route:?}");
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(body["message"], "member_pane_unseated", "{route:?}");
        }
        let mut unseated = Vec::new();
        for route in [Route::MessageWrite, Route::MessageSent] {
            let response = prepare(route, ("", Some("a")), "other").await;
            let status = response.status().as_u16();
            let body: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            unseated.push((route, status, body["message"].as_str().unwrap().to_owned()));
        }
        assert_eq!(
            unseated,
            [Route::MessageWrite, Route::MessageSent].map(|route| (route, 403, "message_source_seat_required".to_owned()))
        );
    })
    .await;
}

#[tokio::test]
async fn message_prepare_rechecks_the_original_session_before_issuing_a_proof() {
    use azami_formation::RunTransition;
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            ExecuteFormationEntryRequest, PrepareFormationEntryRequest,
            PrepareFormationEntryResponse, PrepareTeamMessage, SubmitTeamMessage,
            execute_formation_entry_request::Command, prepare_team_message::Destination,
        },
        formation_entry::Intent,
    };
    use azami_storage::test_fixtures::fixture_message_preparation_count;
    use sha2::{Digest as _, Sha256};

    fn snapshot(
        connections: &WorkerConnections,
        generation: &str,
        sequence: u64,
        session: Option<&str>,
        foreground: Option<String>,
    ) {
        let panes = session
            .map(|session| ObservedPane {
                pane_id: "a".into(),
                session: (!session.is_empty())
                    .then(|| ObservedSession {
                        session_id: session.into(),
                        foreground_launch: foreground,
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            })
            .into_iter()
            .collect();
        connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    }

    let body = b"Message prepared only for its original session";
    let digest: [u8; 32] = Sha256::digest(body).into();
    async fn recorded(fixture: &Fixture) -> usize {
        fixture
            .transport
            .storage
            .read_run_events(&RunId("a".into()))
            .await
            .unwrap()
            .into_iter()
            .filter(|row| {
                matches!(
                    row.entry.event.transition,
                    RunTransition::RecordMessage { .. }
                )
            })
            .count()
    }
    type Update = fn(&WorkerConnections);
    let cases: [(&str, Update, u16); 6] = [
        (
            "missing evidence",
            |c| snapshot(c, "generation", 2, Some(""), None),
            200,
        ),
        (
            "new revision",
            |c| snapshot(c, "generation", 2, Some("a"), Some("1".repeat(64))),
            200,
        ),
        (
            "new generation",
            |c| {
                c.connect(
                    "node",
                    "replacement",
                    WorkerResources::default(),
                    vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
                );
                snapshot(c, "replacement", 1, Some("a"), None);
            },
            200,
        ),
        (
            "different session",
            |c| snapshot(c, "generation", 2, Some("b"), None),
            403,
        ),
        (
            "known different session while the replacement has no snapshot",
            |c| {
                snapshot(c, "generation", 2, Some("b"), None);
                c.connect(
                    "node",
                    "replacement",
                    WorkerResources::default(),
                    vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
                );
            },
            403,
        ),
        (
            "absent pane",
            |c| snapshot(c, "generation", 2, None, None),
            503,
        ),
    ];
    for (label, update, status) in cases {
        Fixture::sqlite(async |fixture| {
            fixture.seed("a", "owner").await;
            fixture.observe(1, "a").await;
            let prepare = async |session: &str| {
                fixture
                    .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                    .body(
                        encode_proto(&PrepareFormationEntryRequest {
                            version: 1,
                            route: i32::from(Intent::MessageWrite(digest).route() as u8).into(),
                            team_id: "a".into(),
                            pane_id: "a".into(),
                            session_id: session.into(),
                            payload_digest: Intent::MessageWrite(digest).payload_digest().to_vec(),
                            message_write: Some(PrepareTeamMessage {
                                destination: Some(Destination::OwnCoordinator(true)),
                                body_sha256: digest.to_vec(),
                                ..Default::default()
                            })
                            .into(),
                            ..Default::default()
                        })
                        .unwrap(),
                    )
                    .send()
                    .await
                    .unwrap()
            };
            *fixture
                .transport
                .before_message_observation_recheck
                .lock()
                .unwrap() = Some(update);
            let ready = prepare("a").await;
            assert_eq!(ready.status().as_u16(), status, "{label}");
            if status != 200 {
                assert!(
                    !ready.headers().contains_key(FORMATION_PREPARATION_HEADER),
                    "{label}"
                );
                let refusal: serde_json::Value =
                    serde_json::from_str(&ready.text().await.unwrap()).unwrap();
                assert_eq!(
                    refusal["message"],
                    if status == 503 {
                        azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE
                    } else {
                        "Member binding is no longer current"
                    },
                    "{label}"
                );
                assert_eq!(
                    fixture_message_preparation_count(&fixture.transport.storage)
                        .await
                        .unwrap(),
                    0,
                    "{label}"
                );
                assert_eq!(recorded(fixture).await, 0, "{label}");
                return;
            }
            let proof = ready.headers()[FORMATION_PREPARATION_HEADER].clone();
            let reply: PrepareFormationEntryResponse =
                decode_proto(&ready.bytes().await.unwrap()).unwrap();
            assert_eq!(
                fixture_message_preparation_count(&fixture.transport.storage)
                    .await
                    .unwrap(),
                1,
                "{label}"
            );
            fixture
                .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
                .header(FORMATION_PREPARATION_HEADER, proof)
                .body(
                    encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                            command_id: reply.message_command_id,
                            body: body.to_vec(),
                            ..Default::default()
                        }))),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            assert_eq!(recorded(fixture).await, 1, "{label}");
        })
        .await;
    }
}

#[tokio::test]
async fn refused_message_submissions_release_preparation_capacity() {
    use azami_protocol::{
        FORMATION_PREPARATION_HEADER,
        azami::v1::{
            ExecuteFormationEntryRequest, PrepareFormationEntryRequest,
            PrepareFormationEntryResponse, PrepareTeamMessage, SubmitTeamMessage,
            execute_formation_entry_request::Command, prepare_team_message::Destination,
        },
        formation_entry::Intent,
    };
    use secrecy::ExposeSecret as _;
    use sha2::{Digest as _, Sha256};

    Fixture::sqlite(async |fixture| {
        fixture.seed("a", "owner").await;
        fixture.observe(1, "a").await;
        let body = b"Fixture Message for a revoked sender";
        let digest: [u8; 32] = Sha256::digest(body).into();
        let intent = Intent::MessageWrite(digest);
        let prepare = async |session: &str| {
            let response = fixture
                .rpc("WorkerService/PrepareFormationEntry", "directory-worker")
                .body(
                    encode_proto(&PrepareFormationEntryRequest {
                        version: 1,
                        route: i32::from(intent.route() as u8).into(),
                        team_id: "a".into(),
                        pane_id: "a".into(),
                        session_id: session.into(),
                        payload_digest: intent.payload_digest().to_vec(),
                        message_write: Some(PrepareTeamMessage {
                            destination: Some(Destination::OwnCoordinator(true)),
                            body_sha256: digest.to_vec(),
                            ..Default::default()
                        })
                        .into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let token = response.headers()[FORMATION_PREPARATION_HEADER]
                .to_str()
                .unwrap()
                .to_owned();
            let reply: PrepareFormationEntryResponse =
                decode_proto(&response.bytes().await.unwrap()).unwrap();
            (token, reply.message_command_id)
        };
        let submit = async |token: &str, id: &str, body: &[u8]| {
            fixture
                .rpc("WorkerService/ExecuteFormationEntry", "directory-worker")
                .header(FORMATION_PREPARATION_HEADER, token)
                .body(
                    encode_proto(&ExecuteFormationEntryRequest {
                        command: Some(Command::SubmitMessage(Box::new(SubmitTeamMessage {
                            command_id: id.into(),
                            body: body.to_vec(),
                            ..Default::default()
                        }))),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
        };

        let (token, command) = prepare("a").await;
        let proofs = &fixture.transport.formation_preparations;
        let original = proofs
            .lock()
            .unwrap()
            .inspect(&token, Instant::now().into_std())
            .unwrap();
        let run = RunId("a".into());
        let changes = [
            SeatingChange::Vacate {
                role: RoleId("lead".into()),
                member: MemberId("leader".into()),
            },
            SeatingChange::Add {
                role: RoleId("lead".into()),
                member: MemberId("replacement".into()),
                binding: SeatBinding {
                    window_id: None,
                    session_id: "new-session".into(),
                    ..original.binding.clone()
                },
            },
        ];
        let revision = fixture
            .transport
            .lifecycle
            .load_run(&run)
            .await
            .unwrap()
            .unwrap()
            .seating_revision(&changes);
        fixture
            .transport
            .lifecycle
            .apply_seating_plan(
                &SeatingCommand {
                    run: &run,
                    command_id: "replace-sender",
                    occurred_at: 2,
                    actor: &SeatingActor::Operator {
                        operator_id: "owner".into(),
                    },
                },
                &revision,
                &changes,
                |_| true,
            )
            .await
            .unwrap();

        // Reissue the captured scope to model in-flight proofs without minting
        // more durable reservations than an authorized sender is allowed to hold.
        for _ in 0..1025 {
            let token = proofs
                .lock()
                .unwrap()
                .issue(
                    original.clone(),
                    Instant::now().into_std(),
                    Duration::from_secs(30),
                )
                .unwrap();
            let response = submit(token.expose_secret(), &command, body).await;
            let refusal: serde_json::Value =
                serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(refusal["message"], "message_source_seat_required");
        }
        fixture.observe(2, "new-session").await;
        let (replacement_proof, replacement_command) = prepare("new-session").await;
        assert!(
            fixture
                .transport
                .storage
                .revoke_worker_registration("node")
                .await
                .unwrap()
        );
        let response = submit(&replacement_proof, &replacement_command, body).await;
        let refusal: serde_json::Value =
            serde_json::from_str(&response.text().await.unwrap()).unwrap();
        assert_eq!(refusal["message"], "message_source_seat_required");
        assert!(
            proofs
                .lock()
                .unwrap()
                .inspect(&replacement_proof, Instant::now().into_std())
                .is_none()
        );
        let rows = fixture
            .transport
            .storage
            .read_run_events(&run)
            .await
            .unwrap();
        assert!(!rows.iter().any(|row| matches!(
            row.entry.event.transition,
            azami_formation::RunTransition::RecordMessage { .. }
                | azami_formation::RunTransition::RegisterMessageNotice { .. }
        )));
    })
    .await;
}

#[tokio::test]
async fn an_unpublished_notice_does_not_interrupt_admitted_task_input() {
    notice_observation_gap(false).await;
}

#[tokio::test]
async fn an_unpublished_notice_is_recovered_if_its_retry_loses_the_generation() {
    notice_observation_gap(true).await;
}

async fn notice_observation_gap(replace_generation: bool) {
    use azami_formation::message::MessageRoute;
    use azami_protocol::azami::v1::CreateAssignmentRequest;
    use azami_storage::messages::MessageScope;
    use futures_util::StreamExt as _;
    use tokio::{sync::Notify, time::timeout};

    Fixture::sqlite(async |fixture| {
    fixture.seed("a", "owner").await;
    fixture.seed("b", "owner").await;
    let transport = &fixture.transport;
    let credential = digest("directory-worker");
    let generation = "live";
    let connect = |generation: &str| {
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_INPUT_CAPABILITY,
                WORKER_DELIVERY_RECEIPTS_CAPABILITY,
                WORKER_DELIVERY_REOFFER_CAPABILITY,
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        );
        transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, credential),
                Duration::from_secs(1),
            )
            .unwrap()
    };
    let mut stream = connect(generation);

    let seat = |pane: &str| SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: pane.into(),
    };
    let observe = |generation: &str, sequence, panes: &[&str]| {
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: panes
                                .iter()
                                .map(|pane| ObservedPane {
                                    pane_id: (*pane).into(),
                                    session: ObservedSession {
                                        session_id: (*pane).into(),
                                        ..Default::default()
                                    }
                                    .into(),
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };
    observe(generation, 1, &["a", "b"]);

    let member = MemberId("leader".into());
    let task_team = RunId("b".into());
    crate::run_commands::create_task_with_authority(
        &transport.lifecycle,
        &transport.connections,
        RunPrincipal {
            placement_event: None,
            run: task_team.clone(),
            member: member.clone(),
            role: RoleId("lead".into()),
            binding: seat("b"),
        },
        CreateAssignmentRequest {
            run_id: task_team.0.clone(),
            command_id: "independent-work".into(),
            member_id: member.0.clone(),
            summary: "Complete the independent work".into(),
            acceptance_criteria: vec!["Input once".into()],
            ..Default::default()
        },
        None,
        None,
    )
    .await
    .unwrap();
    let task = timeout(Duration::from_secs(4), stream.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(task.pane_id, "b");

    let admit = async |offer: &Delivery, generation: &str| {
        let delivery = DeliveryId(offer.delivery_id.clone());
        let command = if offer.notice_attempt == 0 {
            format!("worker-bind:{}", delivery.0)
        } else {
            format!(
                "worker-bind:{}:{generation}:{}",
                delivery.0, offer.notice_attempt
            )
        };
        let bind = transport
            .lifecycle
            .bind_delivery_session_with_credential(
                ("node", Some((&fixture.origin, &credential))),
                &DeliveryCommand {
                    delivery: &delivery,
                    command_id: &command,
                    occurred_at: 2,
                },
                DeliveryBindEvidence::native(
                    DeliveryHookEvidence {
                        session_id: offer.expected_session_id.clone(),
                        token_digest: [8; 32],
                    },
                    Some("native".into()),
                ),
                false,
                Some(generation),
                || Ok(()),
            )
            .await
            .unwrap();
        assert!(
            transport
                .storage
                .append_delivery_input_with_credential(
                    &delivery,
                    "node",
                    DeliveryInputBinding {
                        generation,
                        expected_session_id: &offer.expected_session_id,
                        bind_event_id: &bind,
                    },
                    (5000, 20000),
                    Some((&fixture.origin, &credential)),
                    |_| Ok(()),
                )
                .await
                .unwrap()
                .is_some()
        );
    };

    // The Task admission is durable. Its acknowledgment has not reached
    // native input in this simulation of the Worker input gate.
    admit(&task, generation).await;
    assert!(
        transport
            .lifecycle
            .load_run(&task_team)
            .await
            .unwrap()
            .unwrap()
            .delivery_reoffer_target_for(&DeliveryId(task.delivery_id.clone()), "replacement")
            .is_none()
    );

    let team = RunId("a".into());
    let notice_seat = seat("a");
    let scope = MessageScope {
        team: &team,
        member: &member,
        binding: &notice_seat,
        credential: (&fixture.origin, &credential),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let body = b"fixture message";
    let prepared = transport
        .storage
        .prepare_message(
            scope,
            MessageRoute::OwnCoordinator,
            Sha256::digest(body).into(),
        )
        .await
        .unwrap();
    let message = transport
        .storage
        .submit_entry_message(scope, &prepared.command_id, body, || Ok(()))
        .await
        .unwrap();
    let delivery = DeliveryId(format!("delivery:{}", message.receipt.id));

    let committed = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    *transport.connections.recovery_commit_pause.lock().unwrap() =
        Some((Arc::clone(&committed), Arc::clone(&resume)));
    let lose_observation = async {
        committed.notified().await;
        let ledger = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
        assert_eq!(
            ledger.delivery_reoffer_target(&delivery),
            Some((&notice_seat, generation))
        );
        observe(generation, 2, &["b"]);
    };
    if replace_generation {
        let replace = async {
            lose_observation.await;
            let replacement = connect("replacement");
            observe("replacement", 1, &["a", "b"]);
            resume.notify_one();
            replacement
        };
        let (old, mut replacement) = timeout(Duration::from_secs(4), async {
            tokio::join!(stream.next(), replace)
        })
        .await
        .unwrap();
        assert_eq!(
            old.unwrap().unwrap_err().code,
            connectrpc::ErrorCode::Unavailable
        );
        let notice = timeout(Duration::from_secs(4), replacement.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(notice.delivery_id, delivery.0);
        assert_eq!(notice.notice_attempt, 1);
        admit(&notice, "replacement").await;
        return;
    }

    let task_input_ready = Notify::new();
    let task_input_written = Notify::new();
    let change_observation = async {
        lose_observation.await;
        *transport.connections.recovery_commit_pause.lock().unwrap() =
            Some((Arc::clone(&committed), Arc::clone(&resume)));
        resume.notify_one();

        committed.notified().await;
        let ledger = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
        assert!(
            ledger
                .message_notice_attempt(&delivery)
                .is_some_and(|(attempt, _)| attempt == 2)
        );
        resume.notify_one();
        task_input_ready.notify_one();
        task_input_written.notified().await;
        observe(generation, 3, &["a", "b"]);
    };
    let receive = async {
        // Like the Worker, a ready stream failure wins over an outstanding
        // admission acknowledgment. Record inputs only when the gate stays open.
        let mut native_inputs = Vec::new();
        tokio::select! {
            biased;
            response = stream.next() => {
                panic!("unpublished notice interrupted the admitted Task before input: {response:?}")
            }
            () = task_input_ready.notified() => native_inputs.push(task.delivery_id.clone()),
        }
        task_input_written.notify_one();
        let notice = stream.next().await.unwrap().unwrap();
        assert_eq!(notice.delivery_id, delivery.0);
        assert_eq!(notice.notice_attempt, 2);
        admit(&notice, generation).await;
        native_inputs.push(notice.delivery_id);
        native_inputs
    };
    let ((), inputs) = timeout(Duration::from_secs(5), async {
        tokio::join!(change_observation, receive)
    })
    .await
    .unwrap();
    assert_eq!(inputs, [task.delivery_id, delivery.0]);

    assert!(
        transport
            .storage
            .message_notice_candidates("node", "replacement")
            .await
            .unwrap()
            .is_empty()
    );
    }).await;
}
