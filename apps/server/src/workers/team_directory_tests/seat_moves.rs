//! A committed seat move must reach every offer made to the previous window.

use super::*;
use azami_formation::message::MessageRoute;
use azami_protocol::{
    WORKER_DIRECT_DELIVERY_CAPABILITY, WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY,
    azami::v1::{
        ContinuationBinding, DeliveryAction, ReconnectMemberSeatRequest,
        ReconnectMemberSeatResponse,
        reconnect_member_seat_request::{ExitEvidence, Source},
        reconnect_member_seat_response::Outcome,
    },
};
use azami_storage::{
    messages::MessageScope,
    reconnect::{ReconnectOutcome, ReconnectWrite, SourceState},
};
use connectrpc::ServiceStream;
use futures_util::StreamExt as _;

const TEAM: &str = "run:moving-seat";
const WRITER: &str = "run:writer";
const OLD_WINDOW: &str = "old-window";
const NEW_WINDOW: &str = "new-window";
const SESSION: &str = r#"["herdr:claude","claude","original"]"#;
const NEXT_SESSION: &str = r#"["herdr:claude","claude","replacement"]"#;
const LAUNCH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn pane(id: &str, window: &str, session: &str) -> ObservedPane {
    ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            foreground_launch: Some(LAUNCH.into()),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

struct MovingSeat<'a> {
    fixture: &'a Fixture,
    offers: ServiceStream<Delivery>,
}

impl<'a> MovingSeat<'a> {
    /// Start with one Message already offered to the seated window.
    async fn offered(fixture: &'a Fixture) -> (Self, String) {
        let (seat, offer) = Self::first_offer(fixture).await;
        (seat, offer.delivery_id)
    }

    async fn first_offer(fixture: &'a Fixture) -> (Self, Delivery) {
        fixture.seed(WRITER, "operator").await;
        fixture
            .seed_team(TEAM, "operator", SESSION, "node", Some(OLD_WINDOW), None)
            .await;
        let connections = &fixture.transport.connections;
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
            ],
        );
        let offers = connections.subscribe("node", "generation").unwrap();
        let mut seat = Self { fixture, offers };
        seat.observe(1, vec![pane(TEAM, OLD_WINDOW, SESSION)]).await;
        let delivery = seat.record_message("Offered before the move").await;
        fixture.transport.push_direct_node("node", None).await;
        let offer = seat.next().await;
        assert_eq!(offer.delivery_id, delivery);
        assert_eq!(offer.window_id.as_deref(), Some(OLD_WINDOW));
        seat.settle().await;
        (seat, offer)
    }

    async fn observe(&self, sequence: u64, panes: Vec<ObservedPane>) {
        self.fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes,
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

    /// Commit a Message without waking its delivery.
    async fn record_message(&self, body: &str) -> String {
        let storage = &self.fixture.transport.storage;
        let credential = digest("directory-worker");
        let scope = MessageScope {
            team: &RunId(WRITER.into()),
            member: &MemberId("leader".into()),
            binding: &SeatBinding {
                node_id: "node".into(),
                pane_id: WRITER.into(),
                session_id: WRITER.into(),
                window_id: None,
            },
            credential: (&self.fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let prepared = storage
            .prepare_message(
                scope,
                MessageRoute::TeamCoordinator(RunId(TEAM.into())),
                digest(body),
            )
            .await
            .unwrap();
        let written = storage
            .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
            .await
            .unwrap();
        format!("delivery:{}", written.receipt.id)
    }

    async fn next(&mut self) -> Delivery {
        tokio::time::timeout(crate::HANG_GUARD, self.offers.next())
            .await
            .expect("the seat move did not reach its deliveries")
            .unwrap()
            .unwrap()
    }

    async fn expect_withdrawal(&mut self, delivery: &str) {
        let withdrawn = self.next().await;
        assert_eq!(
            withdrawn.action.as_known(),
            Some(DeliveryAction::WithdrawDirect)
        );
        assert_eq!(withdrawn.delivery_id, delivery);
        assert_eq!(withdrawn.window_id.as_deref(), Some(OLD_WINDOW));
    }

    /// Report that the seated window refused the offer before any input.
    async fn refuse(&self, offer: &Delivery) {
        self.fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(
                    &azami_protocol::azami::v1::ReportDirectDeliveryOutcomeRequest {
                        delivery_id: offer.delivery_id.clone(),
                        connection_generation: "generation".into(),
                        window_id: offer.window_id.clone(),
                        direct_offer_reference: offer.direct_offer_reference.clone(),
                        outcome: azami_protocol::azami::v1::DirectDeliveryOutcome::NotHandedOff
                            .into(),
                        reason: "The endpoint rejected input before accepting it.".into(),
                        ..Default::default()
                    },
                )
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    /// Wait until no dispatch is running or scheduled.
    async fn settle(&self) {
        let connections = &self.fixture.transport.connections;
        let retry = connections.direct_retry("node", "generation").unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            while retry.lock().unwrap().running {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("dispatch must finish");
    }

    /// Commit a move after a dispatch has looked for seat changes and before it reads the seats.
    async fn move_during_a_dispatch(&self, session: &str, window: &str, command: &str) {
        let transport = Arc::clone(&self.fixture.transport);
        let (reached, reading) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(reached);
        let pass = tokio::spawn(async move { transport.push_direct_node("node", None).await });
        let finish_pass = reading.await.unwrap();
        self.commit_move_to("node", session, window, command).await;
        finish_pass.send(()).unwrap();
        pass.await.unwrap();
        self.fixture
            .transport
            .wake_seat_changes(tokio::time::Instant::now());
        self.settle().await;
    }

    /// Dispatch once more and check that the connection has nothing left to send.
    async fn expect_nothing_more(&mut self) {
        self.fixture.transport.push_direct_node("node", None).await;
        self.settle().await;
        let next = tokio::time::timeout(Duration::from_millis(50), self.offers.next()).await;
        assert!(next.is_err(), "{next:?}");
    }

    /// Commit a move without waking its deliveries.
    async fn commit_move(&self) {
        self.commit_move_to("node", NEXT_SESSION, NEW_WINDOW, "move-during-a-dispatch")
            .await;
    }

    async fn commit_move_to(&self, node: &str, session: &str, window: &str, command: &str) {
        let storage = &self.fixture.transport.storage;
        let team = RunId(TEAM.into());
        let member = MemberId("leader".into());
        let credential = digest(if node == "node" {
            "directory-worker"
        } else {
            "other-worker"
        });
        let authority = azami_storage::RebindAuthority::EnrolledCoordinator {
            origin: &self.fixture.origin,
            digest: &credential,
        };
        let (_, previous_placement) = storage
            .read_rebind_placement(&team, &authority, &member)
            .await
            .unwrap();
        storage
            .rebind_member_with_delivery(
                azami_storage::MemberRebind {
                    run: &team,
                    member: &member,
                    previous_placement: &previous_placement,
                    destination: &SeatBinding {
                        node_id: node.into(),
                        pane_id: TEAM.into(),
                        session_id: session.into(),
                        window_id: None,
                    },
                    binding_revision: "fixture-revision",
                    command_id: command,
                    occurred_at: 2,
                },
                authority,
                azami_storage::RebindDelivery::Native,
                async |_, _| Ok(((), Ok(Some(window.into())))),
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_move_counted_while_a_dispatch_finishes_still_withdraws_its_offer() {
    Fixture::sqlite(async |fixture| {
        let (mut seat, delivery) = MovingSeat::offered(fixture).await;
        let transport = &fixture.transport;
        let (reached, reading) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .before_waiting_direct_read
            .lock()
            .unwrap() = Some(reached);
        // This pass has already looked for retired placements and found none.
        transport.wake_seat_changes(tokio::time::Instant::now());
        let finish_pass = reading.await.unwrap();

        seat.commit_move().await;
        let (reached, counted) = tokio::sync::oneshot::channel();
        *transport
            .direct_dispatch
            .after_counting_seat_change
            .lock()
            .unwrap() = Some(reached);
        let waking = Arc::clone(transport);
        let wake = tokio::task::spawn_blocking(move || {
            waking.wake_seat_changes(tokio::time::Instant::now());
        });
        let finish_wake = counted.await.unwrap();
        finish_pass.send(()).unwrap();
        seat.settle().await;
        finish_wake.send(()).unwrap();
        wake.await.unwrap();

        seat.expect_withdrawal(&delivery).await;
    })
    .await;
}

#[tokio::test]
async fn a_reconnected_member_loses_its_old_offer_and_receives_waiting_messages() {
    Fixture::sqlite(async |fixture| reconnect_moves_deliveries(fixture, false).await).await;
}

#[tokio::test]
async fn confirming_an_unanswered_reconnect_also_moves_its_deliveries() {
    Fixture::sqlite(async |fixture| reconnect_moves_deliveries(fixture, true).await).await;
}

async fn reconnect_moves_deliveries(fixture: &Fixture, reply_lost: bool) {
    const COMMAND: &str = "reconnect-after-exit";
    let (mut seat, delivery) = MovingSeat::offered(fixture).await;
    seat.observe(2, vec![pane(TEAM, NEW_WINDOW, NEXT_SESSION)])
        .await;
    seat.settle().await;
    let waiting = seat.record_message("Written before the reconnect").await;
    if reply_lost {
        // The Ledger committed, but this Server never learned the result.
        let committed = fixture
            .transport
            .storage
            .reconnect_member(
                (&fixture.origin, &digest("directory-worker")),
                ReconnectWrite {
                    command: COMMAND,
                    team: Some(&RunId(TEAM.into())),
                    member: &MemberId("leader".into()),
                    destination: &SeatBinding {
                        node_id: "node".into(),
                        pane_id: TEAM.into(),
                        session_id: NEXT_SESSION.into(),
                        window_id: None,
                    },
                    revision: "fixture-revision",
                    sources: &[(SESSION.into(), SourceState::Ended)].into(),
                    occurred_at: 2,
                },
                async |_| ((), Ok(None)),
            )
            .await
            .unwrap();
        assert!(matches!(committed, ReconnectOutcome::Moved { .. }));
    }
    let sources = if reply_lost {
        vec![]
    } else {
        vec![Source {
            session_id: SESSION.into(),
            evidence: ExitEvidence::Ended.into(),
            ..Default::default()
        }]
    };
    let response = fixture
        .rpc("WorkerService/ReconnectMemberSeat", "directory-worker")
        .body(
            encode_proto(&ReconnectMemberSeatRequest {
                connection_generation: "generation".into(),
                command_id: COMMAND.into(),
                team_id: TEAM.into(),
                member_id: "leader".into(),
                destination: ContinuationBinding {
                    pane_id: TEAM.into(),
                    session_id: NEXT_SESSION.into(),
                    ..Default::default()
                }
                .into(),
                foreground_launch: LAUNCH.into(),
                sources,
                lookup: reply_lost,
                ..Default::default()
            })
            .unwrap(),
        )
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.bytes().await.unwrap();
    assert!(status.is_success(), "{}", String::from_utf8_lossy(&body));
    let response: ReconnectMemberSeatResponse = decode_proto(&body).unwrap();
    assert_eq!(response.outcome.as_known(), Some(Outcome::Moved));

    seat.expect_withdrawal(&delivery).await;
    let offered = seat.next().await;
    assert_eq!(offered.delivery_id, waiting);
    assert_eq!(offered.window_id.as_deref(), Some(NEW_WINDOW));
}

#[tokio::test]
async fn a_dispatch_that_reads_the_new_seat_withdraws_the_old_offer_first() {
    Fixture::sqlite(async |fixture| {
        let (mut seat, mut previous) = MovingSeat::first_offer(fixture).await;
        // The seat returns to its first window, so a stale withdrawal would name a current window.
        for (sequence, window, session) in [(2, NEW_WINDOW, NEXT_SESSION), (3, OLD_WINDOW, SESSION)]
        {
            seat.refuse(&previous).await;
            seat.observe(sequence, vec![pane(TEAM, window, session)])
                .await;
            seat.settle().await;
            seat.move_during_a_dispatch(session, window, &format!("move-{sequence}"))
                .await;

            let withdrawn = seat.next().await;
            assert_eq!(
                withdrawn.action.as_known(),
                Some(DeliveryAction::WithdrawDirect)
            );
            assert_eq!(withdrawn.delivery_id, previous.delivery_id);
            assert_eq!(withdrawn.window_id, previous.window_id);
            assert_eq!(withdrawn.expected_session_id, previous.expected_session_id);
            assert_eq!(
                withdrawn.direct_offer_reference,
                previous.direct_offer_reference
            );
            let moved = seat.next().await;
            assert_eq!(moved.action.as_known(), Some(DeliveryAction::DirectHandOff));
            assert_eq!(moved.delivery_id, previous.delivery_id);
            assert_eq!(moved.window_id.as_deref(), Some(window));
            seat.expect_nothing_more().await;
            previous = moved;
        }
    })
    .await;
}

#[tokio::test]
async fn a_dispatch_that_reads_the_new_seat_keeps_unconfirmed_input_out_of_it() {
    Fixture::sqlite(async |fixture| {
        let (mut seat, delivery) = MovingSeat::offered(fixture).await;
        seat.observe(2, vec![pane(TEAM, NEW_WINDOW, NEXT_SESSION)])
            .await;
        seat.settle().await;
        seat.move_during_a_dispatch(NEXT_SESSION, NEW_WINDOW, "move")
            .await;

        seat.expect_withdrawal(&delivery).await;
        seat.expect_nothing_more().await;
    })
    .await;
}

#[tokio::test]
async fn a_busy_old_node_keeps_unconfirmed_input_out_of_the_new_node() {
    for refused in [true, false] {
        Fixture::sqlite(async |fixture| {
            let (mut seat, first) = MovingSeat::first_offer(fixture).await;
            if refused {
                seat.refuse(&first).await;
                seat.settle().await;
            }
            let transport = &fixture.transport;
            let connections = &transport.connections;
            azami_storage::test_fixtures::seed_enrolled_worker(
                &transport.storage,
                "other-node",
                &fixture.origin,
                &digest("other-worker"),
            )
            .await
            .unwrap();
            connections.connect(
                "other-node",
                "other",
                WorkerResources::default(),
                vec![
                    WORKER_OBSERVATIONS_CAPABILITY.into(),
                    WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                    WORKER_DIRECT_FINAL_REFUSAL_CAPABILITY.into(),
                ],
            );
            let mut moved = connections.subscribe("other-node", "other").unwrap();
            connections
                .report_observations(
                    "other-node",
                    ReportObservationsRequest {
                        connection_generation: "other".into(),
                        sequence: 1,
                        report: Some(report_observations_request::Report::Snapshot(Box::new(
                            ObservationSnapshot {
                                panes: vec![pane(TEAM, NEW_WINDOW, NEXT_SESSION)],
                                ..Default::default()
                            },
                        ))),
                        ..Default::default()
                    },
                )
                .unwrap();

            // The new Node does not wait for the old one, whose dispatch is still running.
            let (_, gate) = connections.direct_gate("node").unwrap();
            let busy = gate.lock_owned().await;
            seat.commit_move_to("other-node", NEXT_SESSION, NEW_WINDOW, "move")
                .await;
            transport.wake_seat_changes(tokio::time::Instant::now());
            transport.push_direct_node("other-node", None).await;
            if refused {
                let offer = tokio::time::timeout(Duration::from_secs(10), moved.next())
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                assert_eq!(offer.action.as_known(), Some(DeliveryAction::DirectHandOff));
                assert_eq!(offer.delivery_id, first.delivery_id);
            }
            let next = tokio::time::timeout(Duration::from_millis(50), moved.next()).await;
            assert!(next.is_err(), "{next:?}");
            drop(busy);
            seat.expect_withdrawal(&first.delivery_id).await;
            seat.expect_nothing_more().await;
        })
        .await;
    }
}

#[tokio::test]
async fn reconnecting_from_the_current_seat_succeeds_without_recording_a_move() {
    Fixture::sqlite(async |fixture| {
        fixture.seed_at_session(TEAM, "operator", SESSION).await;
        let transport = &fixture.transport;
        let connections = &transport.connections;
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![WORKER_OBSERVATIONS_CAPABILITY.into()],
        );
        let _offers = connections.subscribe("node", "generation").unwrap();
        let team = RunId(TEAM.into());
        // Recording observations directly leaves the seat's window marker unchanged.
        let observe = |sequence, panes| {
            connections
                .report_observations(
                    "node",
                    ReportObservationsRequest {
                        connection_generation: "generation".into(),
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
        };
        let reconnect = async |command: &str, team: &str, member: &str| {
            let response = fixture
                .rpc("WorkerService/ReconnectMemberSeat", "directory-worker")
                .body(
                    encode_proto(&ReconnectMemberSeatRequest {
                        connection_generation: "generation".into(),
                        command_id: command.into(),
                        team_id: team.into(),
                        member_id: member.into(),
                        destination: ContinuationBinding {
                            pane_id: TEAM.into(),
                            session_id: SESSION.into(),
                            ..Default::default()
                        }
                        .into(),
                        foreground_launch: LAUNCH.into(),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap();
            let status = response.status();
            let body = response.bytes().await.unwrap();
            assert!(status.is_success(), "{}", String::from_utf8_lossy(&body));
            decode_proto::<ReconnectMemberSeatResponse>(&body).unwrap()
        };
        let window = async || {
            let seats = transport.storage.direct_seats_for_team(&team).await;
            seats.unwrap()["leader"].2.clone()
        };
        let recorded = transport.storage.read_run_latest_sequence(&team).await;

        for (sequence, current) in [(1, OLD_WINDOW), (2, NEW_WINDOW)] {
            observe(sequence, vec![pane(TEAM, current, SESSION)]);
            for (team, member) in [("", "lead"), (TEAM, "leader")] {
                let command = format!("current-{sequence}-{member}");
                let response = reconnect(&command, team, member).await;
                assert_eq!(
                    response.outcome.as_known(),
                    Some(Outcome::Moved),
                    "{command}"
                );
                assert_eq!(response.team_id, TEAM);
                assert_eq!(response.member_id, "leader");
                assert_eq!(window().await.as_deref(), Some(current), "{command}");
            }
        }
        let response = reconnect("another-member", "", "reviewer").await;
        assert_eq!(response.outcome.as_known(), Some(Outcome::NoPlacement));

        // The recorded window still belongs to another pane, so its marker cannot move.
        observe(
            3,
            vec![
                pane(TEAM, "later-window", SESSION),
                pane("another-pane", NEW_WINDOW, NEXT_SESSION),
            ],
        );
        let response = reconnect("recorded-window-in-use", TEAM, "leader").await;
        assert_eq!(response.outcome.as_known(), Some(Outcome::NoPlacement));
        assert_eq!(window().await.as_deref(), Some(NEW_WINDOW));
        assert_eq!(
            transport
                .storage
                .read_run_latest_sequence(&team)
                .await
                .unwrap(),
            recorded.unwrap(),
            "reconnecting from the current seat must not change the Ledger"
        );
    })
    .await;
}
