//! A receiver drops input beyond its queue and rate limits without telling the sender.

use super::*;
use azami_formation::message::MessageRoute;
use azami_protocol::{
    WORKER_DELIVERY_OFFERS_CAPABILITY, WORKER_DELIVERY_RECEIPTS_CAPABILITY,
    WORKER_DIRECT_DELIVERY_CAPABILITY,
    azami::v1::{
        DeliveryAction, DeliveryHookEvidence, DeliveryReceipt, DirectDeliveryOutcome,
        DirectDeliveryRoute, ReceiptSource, ReceiptStage, RecordDeliveryReceiptRequest,
        ReportDirectDeliveryOutcomeRequest,
    },
};
use azami_storage::messages::MessageScope;
use connectrpc::ServiceStream;
use futures_util::{FutureExt as _, StreamExt as _};
use sha2::Sha256;

const TEAM: &str = "run:receiver";
const WRITER: &str = "run:writer";
const WINDOW: &str = "receiver-window";
const SESSION: &str = r#"["herdr:claude","claude","receiver"]"#;
const LAUNCH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// Measured with Claude Code 2.1.358. Input beyond either limit is dropped
/// after the socket accepted it, so the handoff still succeeds.
const QUEUE: usize = 50;
const BURST: u32 = 30;
const SECONDS_PER_INPUT: u32 = 2;

fn pane(id: &str, window: &str, session: &str, launch: Option<&str>) -> ObservedPane {
    ObservedPane {
        pane_id: id.into(),
        window_id: Some(window.into()),
        session: ObservedSession {
            session_id: session.into(),
            agent_runtime_id: Some("claude-code".into()),
            foreground_launch: launch.map(str::to_owned),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

struct Receiver<'a> {
    fixture: &'a Fixture,
    offers: ServiceStream<Delivery>,
    queue: Vec<Delivery>,
    /// Seconds of refill left in the rate limit.
    allowance: u32,
    dropped: Vec<String>,
    read: Vec<String>,
}

impl<'a> Receiver<'a> {
    async fn open(fixture: &'a Fixture) -> Self {
        fixture.seed(WRITER, "operator").await;
        fixture
            .seed_team(TEAM, "operator", SESSION, "node", Some(WINDOW), None)
            .await;
        let connections = &fixture.transport.connections;
        connections.connect(
            "node",
            "generation",
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
            ],
        );
        let offers = connections.subscribe("node", "generation").unwrap();
        fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: "generation".into(),
                    sequence: 1,
                    report: Some(report_observations_request::Report::Snapshot(Box::new(
                        ObservationSnapshot {
                            panes: vec![pane(TEAM, WINDOW, SESSION, Some(LAUNCH))],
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
        Self {
            fixture,
            offers,
            queue: Vec::new(),
            allowance: BURST * SECONDS_PER_INPUT,
            dropped: Vec::new(),
            read: Vec::new(),
        }
    }

    async fn write(&self, count: usize) -> Vec<String> {
        let storage = &self.fixture.transport.storage;
        let credential = digest("directory-worker");
        let (team, member) = (RunId(WRITER.into()), MemberId("leader".into()));
        let binding = SeatBinding {
            node_id: "node".into(),
            pane_id: WRITER.into(),
            session_id: WRITER.into(),
            window_id: None,
        };
        let scope = MessageScope {
            team: &team,
            member: &member,
            binding: &binding,
            credential: (&self.fixture.origin, &credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let mut deliveries = Vec::new();
        for index in 0..count {
            let body = format!("Message {index}");
            let prepared = storage
                .prepare_message(
                    scope,
                    MessageRoute::TeamCoordinator(RunId(TEAM.into())),
                    digest(&body),
                )
                .await
                .unwrap();
            let written = storage
                .submit_direct_message(scope, &prepared.command_id, body.as_bytes(), || Ok(()))
                .await
                .unwrap();
            deliveries.push(format!("delivery:{}", written.receipt.id));
        }
        deliveries
    }

    /// Dispatch until the Server offers nothing more, as the Worker would.
    async fn deliver(&mut self) {
        loop {
            self.fixture.transport.push_direct_node("node", None).await;
            self.settle().await;
            let mut progressed = false;
            while let Some(Some(offer)) = self.offers.next().now_or_never() {
                let offer = offer.unwrap();
                if offer.action.as_known() == Some(DeliveryAction::DirectHandOff)
                    && !offer.retransmission
                {
                    progressed = true;
                    self.accept(offer).await;
                }
            }
            if !progressed {
                return;
            }
        }
    }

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

    async fn accept(&mut self, offer: Delivery) {
        self.fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    connection_generation: "generation".into(),
                    delivery_id: offer.delivery_id.clone(),
                    outcome: DirectDeliveryOutcome::HandedOff.into(),
                    route: DirectDeliveryRoute::SessionSocket.into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    socket_process: Some(format!("123:456:{LAUNCH}")),
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        if self.queue.len() == QUEUE || self.allowance < SECONDS_PER_INPUT {
            self.dropped.push(offer.delivery_id);
        } else {
            self.allowance -= SECONDS_PER_INPUT;
            self.queue.push(offer);
        }
    }

    /// End the turn: the receiver reads its whole queue, oldest first.
    async fn read_queue(&mut self, record_start: bool) {
        for offer in std::mem::take(&mut self.queue) {
            if record_start {
                self.record_start(&offer).await;
            }
            self.read.push(offer.delivery_id);
        }
    }

    async fn record_start(&self, offer: &Delivery) {
        let response = self
            .fixture
            .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
            .body(
                encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: format!("hook-turn-started:{}", offer.short_reference),
                    connection_generation: Some("generation".into()),
                    receipt: DeliveryReceipt {
                        delivery_id: offer.short_reference.clone(),
                        stage: ReceiptStage::TurnStarted.into(),
                        source: ReceiptSource::AgentHook.into(),
                        ..Default::default()
                    }
                    .into(),
                    hook_evidence: DeliveryHookEvidence {
                        session_id: "receiver".into(),
                        token_digest: Sha256::digest(offer.short_reference.as_bytes()).to_vec(),
                        ..Default::default()
                    }
                    .into(),
                    require_input_admission: true,
                    ..Default::default()
                })
                .unwrap(),
            )
            .send()
            .await
            .unwrap();
        let status = response.status();
        assert!(status.is_success(), "{}", response.text().await.unwrap());
    }

    /// Let time pass for both the receiver's rate limit and the Ledger.
    async fn pass(&mut self, seconds: u32) {
        self.allowance = (self.allowance + seconds).min(BURST * SECONDS_PER_INPUT);
        azami_storage::test_fixtures::age_direct_handoffs(
            &self.fixture.transport.storage,
            i64::from(seconds) * 1_000,
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn messages_written_while_a_question_is_open_all_arrive_once_it_closes() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        let written = receiver.write(80).await;
        receiver.deliver().await;
        assert_eq!(
            receiver.dropped.len(),
            0,
            "handed to a full receiver and lost"
        );
        for _ in 0..written.len() {
            if receiver.read.len() == written.len() {
                break;
            }
            receiver.read_queue(true).await;
            receiver.pass(60).await;
            receiver.deliver().await;
            assert_eq!(receiver.dropped.len(), 0, "lost after the question closed");
        }
        assert_eq!(
            receiver.read, written,
            "each Message arrives once, in order"
        );
    })
    .await;
}

#[tokio::test]
async fn reading_a_full_queue_does_not_release_more_than_the_receiver_accepts() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.write(60).await;
        for _ in 0..3 {
            receiver.deliver().await;
            receiver.read_queue(true).await;
        }
        assert_eq!(
            receiver.dropped.len(),
            0,
            "released faster than the receiver's rate limit"
        );
        assert!(!receiver.read.is_empty());
    })
    .await;
}
