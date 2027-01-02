use super::*;
use azami_formation::message::MessageRoute;
use azami_protocol::azami::v1::{
    DeliveryHookEvidence, DeliveryReceipt, ReceiptSource, ReceiptStage,
    RecordDeliveryReceiptResponse,
};
use azami_storage::messages::MessageScope;
use futures_util::FutureExt as _;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WindowNoticeCase {
    ReportRestored,
    MessageRestored,
    Missing,
    Changed,
    Corrected(Correction),
}

/// A window that changes while its offer is still in progress.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Correction {
    pub(super) report: bool,
    /// The coordinator moves the seat itself. Otherwise the seat follows its conversation.
    explicit: bool,
    /// The Server already offered the input twice without an outcome.
    reoffered: bool,
}

fn corrections(report: bool) -> impl Iterator<Item = WindowNoticeCase> {
    [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .map(move |(explicit, reoffered)| {
            WindowNoticeCase::Corrected(Correction {
                report,
                explicit,
                reoffered,
            })
        })
}

#[tokio::test]
async fn sqlite_report_window_restored_before_notice() {
    sqlite(WindowNoticeCase::ReportRestored).await;
}

#[tokio::test]
async fn sqlite_message_window_restored_before_notice() {
    sqlite(WindowNoticeCase::MessageRestored).await;
}

#[tokio::test]
async fn sqlite_missing_and_changed_window_notice() {
    sqlite(WindowNoticeCase::Missing).await;
    sqlite(WindowNoticeCase::Changed).await;
}

#[tokio::test]
async fn sqlite_report_in_progress_notifies_its_author_when_the_window_is_corrected() {
    for case in corrections(true) {
        sqlite(case).await;
    }
}

#[tokio::test]
async fn sqlite_message_in_progress_notifies_its_sender_when_the_window_is_corrected() {
    for case in corrections(false) {
        sqlite(case).await;
    }
}

async fn sqlite(case: WindowNoticeCase) {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::WindowNotice(case)).await;
    database.close().expect("remove the closed SQLite fixture");
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_report_window_restored_before_notice() {
    postgres(WindowNoticeCase::ReportRestored).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_window_restored_before_notice() {
    postgres(WindowNoticeCase::MessageRestored).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_missing_and_changed_window_notice() {
    postgres(WindowNoticeCase::Missing).await;
    postgres(WindowNoticeCase::Changed).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_input_in_progress_notifies_its_sender_when_the_window_is_corrected() {
    for case in corrections(true).chain(corrections(false)) {
        postgres(case).await;
    }
}

async fn postgres(case: WindowNoticeCase) {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    exercise_direct_reports(database.url(), DirectReportCase::WindowNotice(case)).await;
}

pub(super) async fn send_message(
    fixture: &Fixture,
    team: &RunId,
    author: &SeatBinding,
    body: &str,
) -> String {
    let storage = &fixture.transport.storage;
    let credential = digest("directory-worker");
    let scope = MessageScope {
        team,
        member: &MemberId("author".into()),
        binding: author,
        credential: (&fixture.origin, &credential),
        confirm_live: &|_| Ok(()),
        commit_gate: None,
    };
    let prepared = storage
        .prepare_message(
            scope,
            MessageRoute::OwnCoordinator,
            Sha256::digest(body).into(),
        )
        .await
        .unwrap();
    let written = storage
        .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
        .await
        .unwrap();
    fixture.transport.push_direct_to(&prepared.recipient).await;
    format!("delivery:{}", written.receipt.id)
}

pub(super) async fn check(
    fixture: &Fixture,
    mut snapshot: ObservationSnapshot,
    mut subscription: ServiceStream<Delivery>,
    delivery: &str,
    body: &str,
    case: WindowNoticeCase,
) {
    let transport = &fixture.transport;
    let storage = &transport.storage;
    let offer = next_for(&mut subscription, delivery).await;
    assert!(offer.message.body.ends_with(body));
    assert_eq!(offer.expected_session_id, "lead");
    assert!(!offer.retransmission);
    let notice = format!("non-delivery:{delivery}");
    let notice_count = async || {
        azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, delivery)
            .await
            .unwrap()
    };
    assert_eq!(notice_count().await, 0);

    let dispatch = transport.connections.direct_gate("node").unwrap().1;
    let guard = dispatch.lock().await;
    let mut missing = snapshot.clone();
    missing.panes.retain(|pane| pane.pane_id != "lead");
    transport
        .connections
        .report_observations("node", observation(2, missing))
        .unwrap();
    let (pause, absent) = tokio::sync::oneshot::channel();
    *transport
        .direct_dispatch
        .before_missing_window_notice
        .lock()
        .unwrap() = Some(pause);
    drop(guard);
    let restore = async {
        let resume = absent.await.unwrap();
        if case == WindowNoticeCase::Missing {
            resume.send(()).unwrap();
            return;
        }
        if case == WindowNoticeCase::Changed {
            snapshot
                .panes
                .iter_mut()
                .find(|pane| pane.pane_id == "lead")
                .unwrap()
                .session
                .as_option_mut()
                .unwrap()
                .session_id = "another-conversation".into();
        }
        fixture
            .observe_and_wait_for_direct_dispatch(async {
                fixture
                    .rpc("WorkerService/ReportObservations", "directory-worker")
                    .body(encode_proto(&observation(3, snapshot)).unwrap())
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap();
                resume.send(()).unwrap();
            })
            .await;
    };
    tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(transport.push_direct_node("node", Some("lead")), restore);
    })
    .await
    .expect("the missing notice decision and subsequent dispatch must finish");
    // Wait for another completed dispatch to check that a genuine notice is not duplicated.
    transport.push_direct_node("node", None).await;

    let before_receipt = notice_count().await;
    let mut offered_notices = 0;
    while let Some(Some(next_offer)) = subscription.next().now_or_never() {
        let next_offer = next_offer.unwrap();
        if next_offer.delivery_id == delivery {
            assert!(next_offer.retransmission, "the body must not be sent twice");
            assert_eq!(next_offer.short_reference, offer.short_reference);
            assert_eq!(next_offer.expected_session_id, offer.expected_session_id);
        }
        offered_notices += usize::from(next_offer.delivery_id == notice);
    }
    let reference = offer.short_reference;
    let receipt = fixture
        .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
        .body(
            encode_proto(&RecordDeliveryReceiptRequest {
                command_id: format!("hook-turn-started:{reference}"),
                connection_generation: Some("reports".into()),
                receipt: DeliveryReceipt {
                    delivery_id: reference.clone(),
                    stage: ReceiptStage::TurnStarted.into(),
                    source: ReceiptSource::AgentHook.into(),
                    ..Default::default()
                }
                .into(),
                hook_evidence: DeliveryHookEvidence {
                    session_id: "lead".into(),
                    token_digest: digest(&reference).to_vec(),
                    ..Default::default()
                }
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
    let receipt: RecordDeliveryReceiptResponse =
        decode_proto(&receipt.bytes().await.unwrap()).unwrap();
    assert!(!receipt.event_id.is_empty());
    assert!(
        storage
            .waiting_direct_messages("node", Some("lead"))
            .await
            .unwrap()
            .iter()
            .all(|row| row.delivery_id != delivery),
        "the late receipt must settle the original delivery",
    );
    let expected = matches!(case, WindowNoticeCase::Missing | WindowNoticeCase::Changed);
    assert_eq!(
        (before_receipt, offered_notices),
        (i64::from(expected), usize::from(expected)),
        "notices before the original start receipt for {case:?}",
    );
}

pub(super) async fn check_correction(
    fixture: &Fixture,
    mut snapshot: ObservationSnapshot,
    mut subscription: ServiceStream<Delivery>,
    delivery: &str,
    case: Correction,
) {
    use azami_protocol::azami::v1::MoveCoordinatorRequest;

    let transport = &fixture.transport;
    let storage = &transport.storage;
    let offer = next_for(&mut subscription, delivery).await;
    let lead = MemberId("lead".into());
    let claim = async |window: &str| {
        storage
            .claim_direct_offer(delivery, "node", window, "lead", &lead, "another-ref")
            .await
            .unwrap()
    };
    let old_window = offer.window_id.as_deref().unwrap();
    if case.reoffered {
        assert!(claim(old_window).await.unwrap().1, "input is now uncertain");
    }
    let notice_count = async || {
        azami_storage::test_fixtures::fixture_direct_message_notice_count(storage, delivery)
            .await
            .unwrap()
    };
    assert_eq!(notice_count().await, 0);

    let window = "reopened-window";
    snapshot
        .panes
        .iter_mut()
        .find(|pane| pane.pane_id == "lead")
        .unwrap()
        .window_id = Some(window.into());
    let correct = async |sequence| {
        let request = observation(sequence, snapshot.clone());
        if case.explicit {
            transport
                .connections
                .report_observations("node", request)
                .unwrap();
            fixture
                .rpc("WorkerService/MoveCoordinator", "directory-worker")
                .body(
                    encode_proto(&MoveCoordinatorRequest {
                        team_id: "run:reports".into(),
                        member_id: "lead".into(),
                        pane_id: "lead".into(),
                        session_id: "lead".into(),
                        command_id: format!("correct-{sequence}"),
                        ..Default::default()
                    })
                    .unwrap(),
                )
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        } else {
            fixture
                .rpc("WorkerService/ReportObservations", "directory-worker")
                .body(encode_proto(&request).unwrap())
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
    };
    correct(2).await;
    let seats = storage
        .direct_seats_for_team(&RunId("run:reports".into()))
        .await
        .unwrap();
    assert_eq!(seats["lead"].2.as_deref(), Some(window), "{case:?}");
    assert_eq!(notice_count().await, 1, "{case:?}");
    let notice = format!("non-delivery:{delivery}");
    let offered = next_for(&mut subscription, &notice).await;
    assert_eq!(offered.member_id, "author");

    correct(3).await;
    transport.push_direct_node("node", None).await;
    assert_eq!(notice_count().await, 1, "{case:?}");
    assert!(
        claim(window).await.is_none(),
        "{case:?}: uncertain input must not reach the corrected window"
    );
    while let Some(Some(next)) = subscription.next().now_or_never() {
        let next = next.unwrap();
        assert!(
            next.action.as_known() != Some(DeliveryAction::DirectHandOff)
                || next.retransmission
                || (next.delivery_id != delivery && next.delivery_id != notice),
            "{case:?}: {next:?}"
        );
    }
}

fn observation(sequence: u64, snapshot: ObservationSnapshot) -> ReportObservationsRequest {
    ReportObservationsRequest {
        connection_generation: "reports".into(),
        sequence,
        report: Some(report_observations_request::Report::Snapshot(Box::new(
            snapshot,
        ))),
        ..Default::default()
    }
}
