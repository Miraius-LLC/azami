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

struct Fixture {
    transport: Arc<WorkerTransport>,
    origin: String,
    http: reqwest::Client,
    server: tokio::task::JoinHandle<()>,
    _reader: azami_storage::LedgerReaderLease,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    async fn new() -> Self {
        let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
        storage
            .migrate(azami_storage::MigrationMode::Explicit)
            .await
            .unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        storage
            .create_worker_pairing("node", &origin, &[17; 32], Duration::from_secs(60))
            .await
            .unwrap();
        storage
            .redeem_worker_pairing(&origin, &[17; 32], &digest("directory-worker"))
            .await
            .unwrap();
        let hashes = crate::config::TokenHashes {
            client: Some(digest("directory-operator")),
            worker: None,
        };
        let transport = Arc::new(WorkerTransport::new(
            storage,
            Duration::from_secs(30),
            ServerCredentialLifetimes::resolve(None, None).unwrap(),
            hashes,
        ));
        transport.connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let router = Arc::clone(&transport)
            .router(false)
            .merge(crate::authenticated_api(
                crate::formation_reads::router(Arc::clone(&transport.lifecycle)),
                hashes,
            ))
            .layer(axum::Extension(Arc::clone(&transport)));
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            transport,
            origin,
            http: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap(),
            server,
            _reader: reader,
        }
    }

    fn rpc(&self, method: &str, bearer: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}/azami.v1.{method}", self.origin))
            .bearer_auth(bearer)
            .header("content-type", "application/proto")
            .header("connect-protocol-version", "1")
    }

    async fn seed(&self, id: &str, owner: &str) {
        let run = RunId(id.into());
        let actor = SeatingActor::Operator {
            operator_id: owner.into(),
        };
        self.transport.lifecycle.start_with_seating(
            &SeatingCommand { run: &run, command_id: &format!("start-{id}"), occurred_at: 1, actor: &actor },
            InitialSeating {
                start: RunStart { definition: FormationDefinition::from_toml("version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n").unwrap(), definition_digest: "fixture".into(), azami_version: "test".into(), policy_version: "1".into(), enrolled_create: None },
                operator_id: owner.into(), communication_tag: None, source_run: None,
                seats: vec![SeatingChange::Add { role: RoleId("lead".into()), member: MemberId("leader".into()), binding: SeatBinding { node_id: "node".into(), pane_id: id.into(), session_id: id.into() } }],
            }, |_| true,
        ).await.unwrap();
    }

    async fn credential(&self, member: &str, session: &str) -> String {
        let binding = MemberCredentialBinding {
            run_id: "a".into(),
            member_id: member.into(),
            pane_id: "a".into(),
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
        self.rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![ObservedPane {
                                pane_id: "a".into(),
                                session: ObservedSession {
                                    session_id: session.into(),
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
            .unwrap()
            .error_for_status()
            .unwrap();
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
async fn team_directory_rejects_replaced_coordinator_credential_and_cursor() {
    let fixture = Fixture::new().await;
    fixture.seed("a", "operator").await;
    fixture.seed("c", "operator").await;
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
}

#[tokio::test]
async fn team_directory_foreign_teams_do_not_change_page_counts_or_tokens() {
    let fixture = Fixture::new().await;
    for id in ["a", "c", "e"] {
        fixture.seed(id, "operator").await;
    }
    fixture.observe(1, "a").await;
    let member = fixture.credential("leader", "a").await;
    for bearer in ["directory-operator", member.as_str()] {
        let before = fixture.pages(bearer).await;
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
        let suffix = if bearer == "directory-operator" {
            "1"
        } else {
            "2"
        };
        for prefix in ["0", "b", "d", "z"] {
            fixture
                .seed(&format!("{prefix}{suffix}"), "foreign-operator")
                .await;
        }
        assert_eq!(fixture.pages(bearer).await, before);
        let continuation: ListActiveTeamsResponse = decode_proto(
            &fixture
                .page(bearer, &before[0].next_page_token)
                .await
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(continuation, before[1]);
    }
}

#[tokio::test]
async fn message_lookup_distinguishes_missing_submission_and_discarded_replies() {
    use azami_protocol::{
        MESSAGE_MEMBER_AUTHORIZATION,
        azami::v1::{
            LookupTeamMessage, PrepareTeamMessage, SubmitTeamMessage, TeamMessageRequest,
            TeamMessageResponse, prepare_team_message::Destination, team_message_request::Action,
            team_message_response::Result as Outcome,
        },
    };
    use sha2::{Digest as _, Sha256};

    let fixture = Fixture::new().await;
    fixture.observe(1, "a").await;
    fixture.seed("a", "owner").await;
    let credential = fixture.credential("leader", "a").await;
    let send = async |action| {
        fixture
            .rpc("WorkerService/TeamMessage", "directory-worker")
            .header(MESSAGE_MEMBER_AUTHORIZATION, format!("Bearer {credential}"))
            .body(
                encode_proto(&TeamMessageRequest {
                    action: Some(action),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
    };
    let prepare = async |body: &str| {
        let reply = send(Action::Prepare(Box::new(PrepareTeamMessage {
            destination: Some(Destination::OwnCoordinator(true)),
            body_sha256: Sha256::digest(body.as_bytes()).to_vec(),
            ..Default::default()
        })))
        .await
        .error_for_status()
        .unwrap();
        let response: TeamMessageResponse = decode_proto(&reply.bytes().await.unwrap()).unwrap();
        let Some(Outcome::Prepared(prepared)) = response.result else {
            panic!("expected a verified preparation");
        };
        prepared.command_id
    };
    let lookup = |id: &str| {
        Action::Lookup(Box::new(LookupTeamMessage {
            command_id: id.into(),
            ..Default::default()
        }))
    };

    let text = "A synthetic private question";
    let prepared = prepare(text).await;
    let response = send(lookup(&prepared)).await.error_for_status().unwrap();
    let pending: TeamMessageResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    assert!(matches!(pending.result, Some(Outcome::Pending(_))));

    // Discard the successful reply. The client did not read its receipt.
    drop(
        send(Action::Submit(Box::new(SubmitTeamMessage {
            command_id: prepared.clone(),
            body: text.as_bytes().to_vec(),
            ..Default::default()
        })))
        .await,
    );
    let response = send(lookup(&prepared)).await.error_for_status().unwrap();
    let recorded: TeamMessageResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    let Some(Outcome::Recorded(recorded)) = recorded.result else {
        panic!("lookup did not recover the committed Message");
    };
    assert_eq!(recorded.message_id, format!("message:{prepared}"));

    // Discard a typed failure reply after a submission has rolled back.
    let rejected = "Bearer aSyntheticFixtureValue123456";
    let preparation = prepare(rejected).await;
    drop(
        send(Action::Submit(Box::new(SubmitTeamMessage {
            command_id: preparation.clone(),
            body: rejected.as_bytes().to_vec(),
            ..Default::default()
        })))
        .await,
    );
    let response = send(lookup(&preparation)).await;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
    let refusal: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    assert_eq!(refusal["code"], "failed_precondition");
    assert_eq!(refusal["message"], "message_outcome_unavailable");
    let response = send(Action::Read(Box::default()))
        .await
        .error_for_status()
        .unwrap();
    let page: TeamMessageResponse = decode_proto(&response.bytes().await.unwrap()).unwrap();
    let Some(Outcome::Page(page)) = page.result else {
        panic!("expected the original mailbox");
    };
    assert_eq!(page.messages.len(), 1);
    assert_eq!(page.messages[0].body.as_deref(), Some(text));
    assert_eq!(page.messages[0].receipt.message_id, recorded.message_id);
    assert!(!format!("{page:?}").contains(text));
}

#[tokio::test]
async fn message_reservation_survives_an_observation_gap_before_publication() {
    use azami_formation::message::MessageRoute;
    use azami_storage::messages::MessageScope;
    use futures_util::StreamExt as _;
    use tokio::{sync::Notify, time::timeout};

    let fixture = Fixture::new().await;
    fixture.seed("a", "owner").await;
    let transport = &fixture.transport;
    let credential = digest("directory-worker");
    let connect = |generation: &str| {
        transport.connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            [
                WORKER_OBSERVATIONS_CAPABILITY,
                WORKER_DELIVERY_OFFERS_CAPABILITY,
                WORKER_DELIVERY_INPUT_CAPABILITY,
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
    let observe = |generation: &str, sequence, has_pane: bool| {
        let panes = has_pane.then(|| ObservedPane {
            pane_id: "a".into(),
            session: ObservedSession {
                session_id: "a".into(),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        });
        transport
            .connections
            .report_observations(
                "node",
                ReportObservationsRequest {
                    connection_generation: generation.into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: panes.into_iter().collect(),
                            ..Default::default()
                        },
                    ))),
                    ..Default::default()
                },
            )
            .unwrap();
    };

    let mut stream = connect("old");
    observe("old", 1, true);
    let team = RunId("a".into());
    let seat = SeatBinding {
        node_id: "node".into(),
        pane_id: "a".into(),
        session_id: "a".into(),
    };
    let scope = MessageScope {
        team: &team,
        member: &MemberId("leader".into()),
        binding: &seat,
        credential: (&fixture.origin, &credential),
        confirm_live: &|_| Ok(()),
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
        .submit_message(scope, &prepared.command_id, body)
        .await
        .unwrap();
    let delivery = DeliveryId(format!("delivery:{}", message.receipt.id));

    let committed = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    *transport.connections.recovery_commit_pause.lock().unwrap() =
        Some((Arc::clone(&committed), Arc::clone(&resume)));
    let lose_observation = async {
        timeout(Duration::from_secs(4), committed.notified())
            .await
            .unwrap();
        let ledger = transport.lifecycle.load_run(&team).await.unwrap().unwrap();
        assert_eq!(
            ledger.delivery_reoffer_target(&delivery),
            Some((&seat, "old"))
        );
        observe("old", 2, false);
        resume.notify_one();
    };
    let (reply, ()) = tokio::join!(
        timeout(Duration::from_secs(4), stream.next()),
        lose_observation
    );
    let refusal = reply
        .expect("a committed offer with invalidated observation must fail the stream")
        .unwrap()
        .unwrap_err();
    assert_eq!(refusal.code, connectrpc::ErrorCode::Unavailable);
    drop(stream);

    let mut recovered = connect("new");
    observe("new", 1, true);
    let offer = timeout(Duration::from_secs(4), recovered.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(offer.delivery_id, delivery.0);
    let bind = transport
        .lifecycle
        .bind_delivery_session_with_credential(
            ("node", Some((&fixture.origin, &credential))),
            &DeliveryCommand {
                delivery: &delivery,
                command_id: &format!("worker-bind:{}:new:{}", delivery.0, offer.notice_attempt),
                occurred_at: 2,
            },
            DeliveryHookEvidence {
                session_id: "a".into(),
                token_digest: [8; 32],
            },
            Some("native".into()),
            Some("new"),
            || Ok(()),
        )
        .await
        .unwrap();
    let admitted = transport
        .storage
        .append_delivery_input_with_credential(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "new",
                expected_session_id: "a",
                bind_event_id: &bind,
            },
            (5000, 20000),
            Some((&fixture.origin, &credential)),
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert!(admitted.is_some());
    drop(recovered);

    let mut next = connect("after-input");
    observe("after-input", 1, true);
    assert!(
        transport
            .storage
            .message_notice_candidates("node", "after-input")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(futures_util::FutureExt::now_or_never(next.next()).is_none());
}
