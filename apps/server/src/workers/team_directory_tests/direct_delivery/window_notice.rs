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
        .submit_direct_message(
            scope,
            &prepared.command_id,
            body.as_bytes(),
            || Ok(()),
            &|_| false,
        )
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
