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

struct Writer<'a> {
    origin: &'a str,
    team: RunId,
    member: MemberId,
    binding: SeatBinding,
    credential: [u8; 32],
}

impl<'a> Writer<'a> {
    fn new(fixture: &'a Fixture) -> Self {
        Self {
            origin: &fixture.origin,
            team: RunId(WRITER.into()),
            member: MemberId("leader".into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: WRITER.into(),
                session_id: WRITER.into(),
                window_id: None,
            },
            credential: digest("directory-worker"),
        }
    }

    fn scope(&self) -> MessageScope<'_> {
        MessageScope {
            team: &self.team,
            member: &self.member,
            binding: &self.binding,
            credential: (self.origin, &self.credential),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        }
    }
}

struct Receiver<'a> {
    fixture: &'a Fixture,
    offers: ServiceStream<Delivery>,
    generation: String,
    queue: Vec<Delivery>,
    handed: Vec<Delivery>,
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
        let offers = Self::attach(fixture, "generation").await;
        let receiver = Self {
            fixture,
            offers,
            generation: "generation".into(),
            queue: Vec::new(),
            handed: Vec::new(),
            allowance: BURST * SECONDS_PER_INPUT,
            dropped: Vec::new(),
            read: Vec::new(),
        };
        receiver.observe(1, None).await;
        receiver
    }

    async fn observe(&self, sequence: u64, activity: Option<&str>) {
        let mut receiver = pane(TEAM, WINDOW, SESSION, Some(LAUNCH));
        receiver.session.get_or_insert_default().activity = activity.map(str::to_owned);
        let sender = pane(
            "sender-pane",
            SENDER_WINDOW,
            SENDER_SESSION,
            Some(SENDER_LAUNCH),
        );
        self.report_panes(sequence, vec![receiver, sender]).await;
    }

    async fn report_panes(&self, sequence: u64, panes: Vec<ObservedPane>) {
        self.fixture
            .rpc("WorkerService/ReportObservations", "directory-worker")
            .body(
                encode_proto(&ReportObservationsRequest {
                    connection_generation: self.generation.clone(),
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

    async fn attach(fixture: &Fixture, generation: &str) -> ServiceStream<Delivery> {
        let connections = &fixture.transport.connections;
        connections.connect(
            "node",
            generation,
            WorkerResources::default(),
            vec![
                WORKER_OBSERVATIONS_CAPABILITY.into(),
                WORKER_DELIVERY_OFFERS_CAPABILITY.into(),
                WORKER_DELIVERY_RECEIPTS_CAPABILITY.into(),
                WORKER_DIRECT_DELIVERY_CAPABILITY.into(),
                WORKER_DELIVERY_INPUT_CAPABILITY.into(),
                WORKER_DELIVERY_REOFFER_CAPABILITY.into(),
                azami_protocol::WORKER_DELIVERY_RECOVERY_CAPABILITY.into(),
                azami_protocol::WORKER_CANCELLATION_NOTICE_CAPABILITY.into(),
            ],
        );
        fixture
            .transport
            .subscribe_node_deliveries(
                "node",
                generation,
                (&fixture.origin, digest("directory-worker")),
                Duration::from_secs(5),
            )
            .unwrap()
    }

    async fn connect(&mut self, generation: &str) {
        self.offers = Self::attach(self.fixture, generation).await;
        self.generation = generation.into();
        self.observe(1, None).await;
    }

    async fn write(&self, count: usize) -> Vec<String> {
        self.write_to(TEAM, count).await
    }

    async fn write_to(&self, recipient: &str, count: usize) -> Vec<String> {
        let storage = &self.fixture.transport.storage;
        let writer = Writer::new(self.fixture);
        let scope = writer.scope();
        let mut deliveries = Vec::new();
        for index in 0..count {
            let body = format!("Message {index} to {recipient}");
            let prepared = storage
                .prepare_message(
                    scope,
                    MessageRoute::TeamCoordinator(RunId(recipient.into())),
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

    async fn accept(&mut self, offer: Delivery) {
        self.report(&offer, DirectDeliveryOutcome::HandedOff).await;
        self.handed.push(offer.clone());
        if self.queue.len() == QUEUE || self.allowance < SECONDS_PER_INPUT {
            self.dropped.push(offer.delivery_id);
        } else {
            self.allowance -= SECONDS_PER_INPUT;
            self.queue.push(offer);
        }
    }

    async fn report(&self, offer: &Delivery, outcome: DirectDeliveryOutcome) {
        let launch = if offer.window_id.as_deref() == Some(WINDOW) {
            LAUNCH
        } else {
            SENDER_LAUNCH
        };
        self.fixture
            .rpc(
                "DirectDeliveryService/ReportDirectDeliveryOutcome",
                "directory-worker",
            )
            .body(
                encode_proto(&ReportDirectDeliveryOutcomeRequest {
                    connection_generation: self.generation.clone(),
                    delivery_id: offer.delivery_id.clone(),
                    outcome: outcome.into(),
                    reason: if outcome == DirectDeliveryOutcome::InputUnknown {
                        "The input could not be confirmed.".into()
                    } else {
                        String::new()
                    },
                    route: DirectDeliveryRoute::SessionSocket.into(),
                    window_id: offer.window_id.clone(),
                    direct_offer_reference: offer.direct_offer_reference.clone(),
                    socket_process: (outcome == DirectDeliveryOutcome::HandedOff)
                        .then(|| format!("123:456:{launch}")),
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
                    connection_generation: Some(self.generation.clone()),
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

/// Hand 30 Messages to a receiver that has reported a start, then lose theirs.
async fn with_thirty_lost_starts(fixture: &Fixture) -> Receiver<'_> {
    let mut receiver = Receiver::open(fixture).await;
    receiver.write(1).await;
    receiver.deliver().await;
    receiver.read_queue(true).await;
    receiver.write(40).await;
    for _ in 0..3 {
        receiver.pass(60).await;
        receiver.deliver().await;
    }
    assert_eq!(receiver.handed.len(), 31, "waits at 30 unread");
    receiver.read_queue(false).await;
    receiver
}

#[tokio::test]
async fn lost_starts_hold_later_messages_for_at_most_half_an_hour() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = with_thirty_lost_starts(fixture).await;
        receiver.pass(28 * 60).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), 31);

        receiver.pass(60).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), 32, "offers one Message as a probe");

        receiver.read_queue(true).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), 41, "the probe releases the rest");
        assert_eq!(receiver.dropped.len(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_receiver_that_lost_every_start_is_offered_input_again() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(45).await;
        receiver.write(3).await;
        receiver.read_queue(false).await;
        let handed = receiver.handed.len();

        receiver.pass(30 * 60).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), handed + 1, "one Message as a probe");
        receiver.read_queue(true).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), handed + 3);
    })
    .await;
}

#[tokio::test]
async fn silence_offers_a_waiting_task() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(45).await;
        receiver.read_queue(false).await;
        receiver.assign("waiting").await;
        receiver.pass(30 * 60).await;
        let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
        assert_eq!(task.delivery_id, "delivery:waiting");
    })
    .await;
}

/// A later Task waits for the cancellation, so neither may wait forever.
#[tokio::test]
async fn silence_offers_a_cancellation_only_after_an_hour() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.assign("obsolete").await;
        let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
        receiver.hand_off_task(&task).await;
        receiver.pile_up(45).await;
        receiver.read_queue(false).await;
        receiver.cancel("obsolete").await;
        receiver.assign("next").await;
        receiver.pass(30 * 60).await;
        assert!(
            receiver.next_task(WAITS).await.is_none(),
            "nobody would learn that this cancellation was lost"
        );

        receiver.pass(30 * 60).await;
        let notice = receiver
            .next_task(ARRIVES)
            .await
            .expect("the cancellation arrives");
        receiver.hand_off_task(&notice).await;
        receiver.pass(30 * 60).await;
        let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
        assert_eq!(task.delivery_id, "delivery:next");
    })
    .await;
}

#[tokio::test]
async fn a_seat_that_no_longer_matches_does_not_use_the_windows_room() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        let earlier = r#"["herdr:claude","claude","earlier"]"#;
        fixture
            .seed_team("run:stale", "operator", earlier, "node", Some(WINDOW), None)
            .await;
        let before = pane("run:stale", WINDOW, earlier, Some(LAUNCH));
        receiver.report_panes(2, vec![before]).await;
        fixture.transport.push_direct_node("node", None).await;
        receiver.observe(3, None).await;
        receiver.write_to("run:stale", 26).await;
        let written = receiver.write(1).await;
        fixture.transport.push_direct_node("node", None).await;
        let offer = receiver.offers.next().now_or_never();
        let offer = offer.expect("the seated Team's Message arrives");
        assert_eq!(offer.unwrap().unwrap().delivery_id, written[0]);
    })
    .await;
}

#[tokio::test]
async fn the_clock_alone_hands_off_the_rest_of_a_burst() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.write(26).await;
        receiver.deliver().await;
        assert!(receiver.handed.len() >= 25);
        if receiver.handed.len() == 25 {
            tokio::time::timeout(ARRIVES, receiver.offers.next())
                .await
                .expect("the refill wakes dispatch")
                .unwrap()
                .unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn a_question_left_open_for_days_never_fills_the_receiver() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.write(1).await;
        receiver.deliver().await;
        receiver.read_queue(true).await;
        receiver.write(80).await;
        receiver.observe(2, Some("blocked")).await;
        for _ in 0..40 {
            receiver.pass(30 * 60).await;
            receiver.deliver().await;
        }
        assert_eq!(receiver.queue.len(), 30);
        assert_eq!(receiver.dropped.len(), 0);

        receiver.read_queue(false).await;
        receiver.observe(3, Some("idle")).await;
        receiver.deliver().await;
        assert_eq!(receiver.queue.len(), 1, "the closed question lets one in");
    })
    .await;
}

#[tokio::test]
async fn a_receiver_without_the_start_hook_is_not_held_by_unread_messages() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.write(70).await;
        for _ in 0..4 {
            receiver.deliver().await;
            receiver.read_queue(false).await;
            receiver.pass(60).await;
        }
        assert_eq!(receiver.read.len(), 70);
        assert_eq!(receiver.dropped.len(), 0);
    })
    .await;
}

#[tokio::test]
async fn reconnecting_the_worker_keeps_what_the_receiver_still_holds() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = with_thirty_lost_starts(fixture).await;
        receiver.connect("replacement").await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), 31);
    })
    .await;
}

#[tokio::test]
async fn a_process_that_ends_unread_still_notifies_each_sender() {
    Fixture::sqlite(async |fixture| {
        let receiver = with_thirty_lost_starts(fixture).await;
        let storage = &fixture.transport.storage;
        let credential = digest("directory-worker");
        for offer in &receiver.handed {
            storage
                .confirm_socket_exit(
                    &offer.delivery_id,
                    "node",
                    &format!("123:456:{LAUNCH}"),
                    (&fixture.origin, &credential),
                    |_| {},
                )
                .await
                .unwrap();
        }
        assert_eq!(
            azami_storage::test_fixtures::unconfirmed_start_notices(storage)
                .await
                .unwrap(),
            30,
            "every Message without a start, and not the one that started"
        );
    })
    .await;
}

impl Receiver<'_> {
    fn principal(&self) -> RunPrincipal {
        RunPrincipal {
            placement_event: None,
            run: RunId(TEAM.into()),
            member: MemberId("leader".into()),
            role: RoleId("lead".into()),
            binding: SeatBinding {
                node_id: "node".into(),
                pane_id: TEAM.into(),
                session_id: SESSION.into(),
                window_id: Some(WINDOW.into()),
            },
        }
    }

    async fn assign(&self, command: &str) -> azami_protocol::azami::v1::CreateAssignmentResponse {
        self.assign_as(self.principal(), "leader", command).await
    }

    /// Assign a Task to the coordinator itself.
    async fn assign_as(
        &self,
        principal: RunPrincipal,
        recipient: &str,
        command: &str,
    ) -> azami_protocol::azami::v1::CreateAssignmentResponse {
        let transport = &self.fixture.transport;
        let run_id = principal.run.0.clone();
        crate::run_commands::create_task_with_authority(
            &transport.lifecycle,
            &transport.connections,
            principal,
            azami_protocol::azami::v1::CreateAssignmentRequest {
                run_id,
                command_id: command.into(),
                member_id: recipient.into(),
                summary: command.into(),
                acceptance_criteria: vec!["One result".into()],
                ..Default::default()
            },
            None,
            Some(transport),
        )
        .await
        .unwrap()
        .body
    }

    /// Record a Task for another Team's coordinator, seated on the sender's conversation.
    async fn assign_elsewhere(&self, team: &str, command: &str) -> Option<i64> {
        let run = RunId(team.into());
        let mut source = self.principal();
        source.run = run.clone();
        source.binding = SeatBinding {
            node_id: "node".into(),
            pane_id: team.into(),
            session_id: SENDER_SESSION.into(),
            window_id: Some(SENDER_WINDOW.into()),
        };
        let created = self
            .fixture
            .transport
            .lifecycle
            .create_task_with_fenced_delivery_ordered(
                &azami_application::RunCommand {
                    run: &run,
                    command_id: command,
                    occurred_at: now_ms().unwrap(),
                },
                &source,
                azami_formation::Task {
                    id: azami_formation::TaskId(format!("task:{command}")),
                    member: source.member.clone(),
                    summary: command.into(),
                    touching: Vec::new(),
                    acceptance: Vec::new(),
                },
                azami_storage::TaskOfferChecks::default(),
                |_, _| Err(azami_formation::DeliveryDeferralReason::WorkerQueueFull),
            )
            .await
            .unwrap();
        created.sequences.first().copied()
    }

    async fn cancel(&self, task: &str) {
        self.fixture
            .transport
            .lifecycle
            .cancel_task_with_entry(
                &azami_application::RunCommand {
                    run: &RunId(TEAM.into()),
                    command_id: "cancel",
                    occurred_at: now_ms().unwrap(),
                },
                &self.principal(),
                azami_formation::TaskId(format!("task:{task}")),
                "No longer needed.".into(),
                None,
            )
            .await
            .unwrap();
    }

    /// The next Task or cancellation, skipping direct deliveries.
    async fn next_task(&mut self, within: Duration) -> Option<Delivery> {
        tokio::time::timeout(within, async {
            loop {
                let offer = self.offers.next().await.unwrap().unwrap();
                if !offer.assignment_id.is_empty() {
                    return offer;
                }
            }
        })
        .await
        .ok()
    }

    /// Report that the socket accepted this Task or cancellation.
    async fn hand_off_task(&self, offer: &Delivery) {
        let response = self
            .fixture
            .rpc("WorkerService/RecordDeliveryReceipt", "directory-worker")
            .body(
                encode_proto(&RecordDeliveryReceiptRequest {
                    command_id: format!("received:{}", offer.delivery_id),
                    connection_generation: Some(self.generation.clone()),
                    receipt: DeliveryReceipt {
                        delivery_id: offer.delivery_id.clone(),
                        stage: ReceiptStage::Received.into(),
                        source: ReceiptSource::Worker.into(),
                        ..Default::default()
                    }
                    .into(),
                    socket_process: Some(format!("123:456:{LAUNCH}")),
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

    async fn unread(&self) -> usize {
        let storage = &self.fixture.transport.storage;
        storage
            .receiver_backlog("node", WINDOW, Some(LAUNCH))
            .await
            .unwrap()
            .unread
    }

    /// Leave a question open until the receiver holds this many Messages.
    async fn pile_up(&mut self, unread: usize) {
        self.write(1).await;
        self.deliver().await;
        self.read_queue(true).await;
        self.write(unread).await;
        while self.queue.len() < unread {
            self.pass(30 * 60).await;
            self.deliver().await;
        }
        self.pass(60).await;
        assert_eq!(self.unread().await, unread);
    }
}

const ARRIVES: Duration = Duration::from_secs(5);
/// Longer than one recovery scan.
const WAITS: Duration = Duration::from_millis(2_500);

#[tokio::test]
async fn a_task_and_its_cancellation_pass_waiting_messages() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(30).await;

        receiver.assign("urgent").await;
        let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
        receiver.hand_off_task(&task).await;
        assert_eq!(receiver.unread().await, 31, "a Task takes a place");

        receiver.cancel("urgent").await;
        let notice = receiver
            .next_task(ARRIVES)
            .await
            .expect("the cancellation arrives");
        receiver.hand_off_task(&notice).await;
        assert_eq!(receiver.unread().await, 32, "a cancellation takes a place");
    })
    .await;
}

#[tokio::test]
async fn a_task_waits_for_a_full_receiver_and_arrives_once_it_reads() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(45).await;

        receiver.assign("held").await;
        assert!(
            receiver.next_task(WAITS).await.is_none(),
            "handed to a receiver that would drop it"
        );

        receiver.read_queue(true).await;
        receiver.pass(60).await;
        let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
        assert_eq!(task.delivery_id, "delivery:held");
    })
    .await;
}

/// More Tasks than one recovery page wait for the full window.
#[tokio::test]
async fn a_full_receiver_does_not_hold_another_windows_task() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        fixture
            .seed_team(
                "sender-pane",
                "operator",
                SENDER_SESSION,
                "node",
                Some(SENDER_WINDOW),
                None,
            )
            .await;
        receiver.pile_up(45).await;
        for index in 0..33 {
            receiver.assign(&format!("held-{index}")).await;
        }
        let other = receiver.assign_elsewhere("sender-pane", "other").await;
        fixture
            .transport
            .connections
            .wake_queued_task_recovery("node", other);
        let task = receiver
            .next_task(ARRIVES)
            .await
            .expect("the other window's Task arrives");
        assert_eq!(task.delivery_id, "delivery:other");
    })
    .await;
}

/// Later registrations take far longer to scan than the receiver's next place takes to open.
#[tokio::test]
async fn a_task_that_only_waits_for_the_pace_does_not_wait_for_a_whole_scan() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        fixture
            .seed_team(
                "closed-pane",
                "operator",
                SENDER_SESSION,
                "node",
                Some(SENDER_WINDOW),
                None,
            )
            .await;
        receiver.write(25).await;
        receiver.deliver().await;
        for index in 0..3 {
            receiver.assign(&format!("urgent-{index}")).await;
            let task = receiver.next_task(ARRIVES).await.expect("room for a Task");
            receiver.hand_off_task(&task).await;
        }

        let paced = receiver.assign("paced").await;
        assert_eq!(
            paced.delivery_deferral_reason.as_known(),
            Some(azami_protocol::azami::v1::DeliveryDeferralReason::WorkerAtCapacity),
            "the burst is used up"
        );
        for index in 0..320 {
            receiver
                .assign_elsewhere("closed-pane", &format!("later-{index}"))
                .await;
        }
        let task = receiver
            .next_task(ARRIVES)
            .await
            .expect("the paced Task arrives once there is room");
        assert_eq!(task.delivery_id, "delivery:paced");
    })
    .await;
}

#[tokio::test]
async fn a_start_releases_waiting_messages_without_another_wake() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(45).await;
        receiver.write(1).await;
        receiver.deliver().await;
        let handed = receiver.handed.len();

        receiver.read_queue(true).await;
        let offer = tokio::time::timeout(ARRIVES, receiver.offers.next())
            .await
            .expect("the start wakes dispatch")
            .unwrap()
            .unwrap();
        assert_eq!(offer.action.as_known(), Some(DeliveryAction::DirectHandOff));
        assert!(
            receiver
                .handed
                .iter()
                .all(|earlier| earlier.delivery_id != offer.delivery_id),
            "{handed} earlier handoffs, and this one is new"
        );
    })
    .await;
}

/// The Messages' own sender receives a notice for each one that ended unread.
async fn exercise_notices(fixture: &Fixture) {
    let mut receiver = with_thirty_lost_starts(fixture).await;
    let storage = &fixture.transport.storage;
    let credential = digest("directory-worker");
    azami_storage::test_fixtures::place_direct_notice_sender(
        storage,
        WRITER,
        "leader",
        &SeatBinding {
            node_id: "node".into(),
            pane_id: "sender-pane".into(),
            session_id: SENDER_SESSION.into(),
            window_id: Some(SENDER_WINDOW.into()),
        },
    )
    .await
    .unwrap();
    for offer in std::mem::take(&mut receiver.handed) {
        storage
            .confirm_socket_exit(
                &offer.delivery_id,
                "node",
                &format!("123:456:{LAUNCH}"),
                (&fixture.origin, &credential),
                |_| {},
            )
            .await
            .unwrap();
    }
    let notices = |receiver: &Receiver<'_>| {
        receiver
            .handed
            .iter()
            .filter(|offer| offer.window_id.as_deref() == Some(SENDER_WINDOW))
            .count()
    };
    receiver.deliver().await;
    // A slow run may regain a place or two before the last offer.
    assert!(
        (25..30).contains(&notices(&receiver)),
        "a notice takes a place as well"
    );
    receiver.pass(60).await;
    receiver.deliver().await;
    assert_eq!(notices(&receiver), 30);
}

const SENDER_WINDOW: &str = "sender-window";
const SENDER_SESSION: &str = r#"["herdr:claude","claude","sender"]"#;
const SENDER_LAUNCH: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[tokio::test]
async fn sqlite_notices_count_toward_the_senders_limits() {
    Fixture::sqlite(async |fixture| exercise_notices(fixture).await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_notices_count_toward_the_senders_limits() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_notices(fixture).await)
        .await;
}

#[tokio::test]
async fn old_unknown_outcomes_do_not_hold_a_receiver_that_reads_again() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.write(1).await;
        receiver.deliver().await;
        receiver.read_queue(true).await;
        for _ in 0..2 {
            receiver.pass(60).await;
            receiver.write(12).await;
            fixture.transport.push_direct_node("node", None).await;
            for _ in 0..12 {
                let offer = receiver.offers.next().await.unwrap().unwrap();
                receiver
                    .report(&offer, DirectDeliveryOutcome::InputUnknown)
                    .await;
            }
        }
        assert_eq!(
            receiver.unread().await,
            24,
            "an unknown input may be unread"
        );

        receiver.pass(30 * 60).await;
        receiver.write(1).await;
        receiver.deliver().await;
        receiver.read_queue(true).await;
        assert_eq!(receiver.unread().await, 0, "the receiver read past them");
        let before = receiver.handed.len();
        receiver.write(10).await;
        receiver.deliver().await;
        assert_eq!(receiver.handed.len(), before + 10);
    })
    .await;
}

#[tokio::test]
async fn an_unobserved_launch_uses_the_process_that_last_accepted_input() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(30).await;
        let storage = &fixture.transport.storage;
        let backlog = async |window, launch| {
            storage
                .receiver_backlog("node", window, launch)
                .await
                .unwrap()
                .unread
        };
        assert_eq!(backlog(WINDOW, None).await, 30);
        assert_eq!(
            backlog(WINDOW, Some(SENDER_LAUNCH)).await,
            0,
            "a new process starts with an empty queue"
        );
        assert_eq!(
            backlog("another-seat", Some(LAUNCH)).await,
            30,
            "every seat of one process shares its queue"
        );
    })
    .await;
}

impl Receiver<'_> {
    /// What the sender's list says about each undelivered Message.
    async fn waiting_reasons(&self) -> Vec<Option<String>> {
        use azami_protocol::azami::v1::{
            ListSentTeamMessages, team_message_request::Action,
            team_message_response::Result as WireResult,
        };
        let request = Action::ListSent(Box::new(ListSentTeamMessages {
            undelivered: true,
            ..Default::default()
        }));
        let writer = Writer::new(self.fixture);
        let transport = &self.fixture.transport;
        let result = transport
            .read_message_action(writer.scope(), request)
            .await
            .unwrap();
        let WireResult::Sent(page) = result else {
            panic!("expected sent Messages")
        };
        page.messages
            .into_iter()
            .filter(|item| item.receipt.delivery_stage.as_deref() == Some("waiting"))
            .map(|item| item.receipt.notice_reason.clone())
            .collect()
    }

    async fn task_reasons(&self) -> Vec<String> {
        let transport = &self.fixture.transport;
        let request = azami_protocol::azami::v1::ReadRunStatusRequest {
            run_id: TEAM.into(),
            ..Default::default()
        };
        crate::formation_reads::read_status_with_entry(
            &transport.lifecycle,
            &transport.connections,
            &self.principal(),
            request,
            None,
        )
        .await
        .unwrap()
        .body
        .delivery_recovery
        .into_iter()
        .filter(|recovery| recovery.state == "waiting")
        .map(|recovery| recovery.reason_code)
        .collect()
    }
}

const FULL: &str = "receiver_at_capacity";

#[tokio::test]
async fn a_message_waiting_for_a_full_receiver_says_so_until_it_is_handed_off() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(30).await;
        receiver.write(2).await;
        receiver.deliver().await;
        assert_eq!(
            receiver.waiting_reasons().await,
            [Some(FULL.into()), Some(FULL.into())]
        );

        receiver.read_queue(true).await;
        receiver.deliver().await;
        assert!(receiver.waiting_reasons().await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn messages_waiting_for_another_reason_do_not_blame_the_receiver() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        // The burst limit lets the last Message go within seconds.
        receiver.write(26).await;
        receiver.deliver().await;
        for reason in receiver.waiting_reasons().await {
            assert_eq!(reason, None);
        }

        receiver.read_queue(true).await;
        receiver.pile_up(30).await;
        receiver.write(1).await;
        receiver.deliver().await;
        let mut hidden = pane(TEAM, WINDOW, SESSION, None);
        hidden.session = None.into();
        receiver.report_panes(2, vec![hidden]).await;
        let reasons = receiver.waiting_reasons().await;
        assert!(!reasons.is_empty());
        for reason in reasons {
            assert_eq!(reason.as_deref(), Some("observation_unavailable"));
        }
    })
    .await;
}

#[tokio::test]
async fn tasks_waiting_for_a_full_receiver_say_so() {
    Fixture::sqlite(async |fixture| {
        let mut receiver = Receiver::open(fixture).await;
        receiver.pile_up(45).await;
        // A Role, an exact selector, and a Member ID select the same window.
        let recipients = [
            ("lead", "first"),
            ("id=leader", "second"),
            ("leader", "third"),
        ];
        for (recipient, command) in recipients {
            let created = receiver
                .assign_as(receiver.principal(), recipient, command)
                .await;
            assert_eq!(
                created.delivery_deferral_reason.as_known(),
                Some(azami_protocol::azami::v1::DeliveryDeferralReason::ReceiverAtCapacity)
            );
        }
        assert_eq!(receiver.task_reasons().await, [FULL, FULL, FULL]);

        receiver.read_queue(true).await;
        receiver.pass(60).await;
        receiver.next_task(ARRIVES).await.expect("the Task arrives");
        assert!(!receiver.task_reasons().await.contains(&FULL.to_owned()));
    })
    .await;
}

/// Move a seat through another process, so this Server still remembers the old one.
async fn move_seat(url: &str, team: &str, destination: &SeatBinding) {
    let storage = azami_storage::Storage::connect(url).await.unwrap();
    let (team, member) = (RunId(team.into()), MemberId("leader".into()));
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, previous) = storage
        .read_rebind_placement(&team, &authority, &member)
        .await
        .unwrap();
    storage
        .rebind_member_with_delivery(
            azami_storage::MemberRebind {
                run: &team,
                member: &member,
                previous_placement: &previous,
                destination,
                binding_revision: "moved",
                command_id: "move",
                occurred_at: 2,
            },
            authority,
            azami_storage::RebindDelivery::Native,
            async |_, _| Ok(((), Ok(destination.window_id.clone()))),
        )
        .await
        .unwrap();
}

/// Assign a Task just after the Member moved between an empty and a full window.
async fn assign_after_a_move(moves_to_full: bool) {
    let database = azami_storage::test_fixtures::SqliteFixture::new()
        .await
        .unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| {
            let mut receiver = Receiver::open(fixture).await;
            let full = receiver.principal().binding;
            let empty = SeatBinding {
                node_id: "node".into(),
                pane_id: "sender-pane".into(),
                session_id: SENDER_SESSION.into(),
                window_id: Some(SENDER_WINDOW.into()),
            };
            fixture
                .seed_team(
                    "sender-pane",
                    "operator",
                    SENDER_SESSION,
                    "node",
                    Some(SENDER_WINDOW),
                    None,
                )
                .await;
            receiver.pile_up(45).await;
            let (team, from, to) = if moves_to_full {
                ("sender-pane", empty, full)
            } else {
                (TEAM, full, empty)
            };
            // The pane address stays, and the other window takes it over.
            let to = SeatBinding {
                pane_id: from.pane_id.clone(),
                ..to
            };
            let run = RunId(team.into());
            fixture.transport.lifecycle.load_run(&run).await.unwrap();
            move_seat(database.url(), team, &to).await;
            let swapped = vec![
                pane("sender-pane", WINDOW, SESSION, Some(LAUNCH)),
                pane(TEAM, SENDER_WINDOW, SENDER_SESSION, Some(SENDER_LAUNCH)),
            ];
            receiver.report_panes(2, swapped).await;
            let mut principal = receiver.principal();
            principal.run = RunId(team.into());
            principal.binding = to.clone();
            let remembered = fixture
                .transport
                .storage
                .last_read_team(&principal.run)
                .unwrap();
            let remembered = remembered.seat_binding(&principal.member).unwrap();
            assert_eq!(remembered.window_id, from.window_id, "the old seat");

            receiver.assign_as(principal, "leader", "moved").await;
            if moves_to_full {
                assert!(
                    receiver.next_task(WAITS).await.is_none(),
                    "handed to a receiver that would drop it"
                );
                receiver.read_queue(true).await;
                receiver.pass(60).await;
            }
            let task = receiver.next_task(ARRIVES).await.expect("the Task arrives");
            assert_eq!(task.delivery_id, "delivery:moved");
            assert_eq!(task.expected_session_id, to.session_id);
        })
        .await;
}

#[tokio::test]
async fn a_task_does_not_wait_for_the_full_window_its_member_left() {
    assign_after_a_move(false).await;
}

#[tokio::test]
async fn a_task_waits_for_the_full_window_its_member_moved_to() {
    assign_after_a_move(true).await;
}

/// Counts logged statements and commits inside the `receiver_check` span.
#[derive(Clone, Default)]
struct CheckSql(Arc<std::sync::Mutex<(usize, usize)>>);

impl<S> tracing_subscriber::Layer<S> for CheckSql
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_event(&self, event: &tracing::Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>) {
        struct Summary(String);
        impl tracing::field::Visit for Summary {
            fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                if field.name() == "summary" {
                    self.0 = value.to_owned();
                }
            }
        }
        let inside = ctx
            .event_scope(event)
            .is_some_and(|mut scope| scope.any(|span| span.name() == "receiver_check"));
        if !inside || event.metadata().target() != "sqlx::query" {
            return;
        }
        let mut summary = Summary(String::new());
        event.record(&mut summary);
        let mut counts = self.0.lock().unwrap();
        match summary.0.split_whitespace().next() {
            Some("BEGIN") => {}
            Some("COMMIT") => counts.1 += 1,
            _ => counts.0 += 1,
        }
    }
}

/// Creating a Task reads the backlog only for a recipient that declares limits.
async fn exercise_check_cost(fixture: &Fixture) {
    use tracing::Instrument as _;
    use tracing_subscriber::prelude::*;

    let receiver = Receiver::open(fixture).await;
    fixture
        .seed_team(
            "sender-pane",
            "operator",
            SENDER_SESSION,
            "node",
            Some(SENDER_WINDOW),
            None,
        )
        .await;
    let mut unlimited = pane("sender-pane", SENDER_WINDOW, SENDER_SESSION, None);
    unlimited.session.get_or_insert_default().agent_runtime_id = Some("codex".into());
    let limited = pane(TEAM, WINDOW, SESSION, Some(LAUNCH));
    receiver.report_panes(2, vec![limited, unlimited]).await;

    let sql = CheckSql::default();
    let _every_thread = crate::workers::tests::keep_log_statements_enabled();
    let _capture =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(sql.clone()));
    for (team, cost) in [("sender-pane", (0, 0)), (TEAM, (3, 1))] {
        let team_id = RunId(team.into());
        fixture
            .transport
            .lifecycle
            .load_run(&team_id)
            .await
            .unwrap();
        *sql.0.lock().unwrap() = (0, 0);
        let (seat, hold) = fixture
            .transport
            .task_receiver_hold(&team_id, "leader")
            .instrument(tracing::info_span!("receiver_check"))
            .await;
        assert!(seat.is_some() && hold.is_none());
        assert_eq!(*sql.0.lock().unwrap(), cost, "{team}");
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_creation_reads_only_a_limited_receivers_backlog() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    Fixture::with_database(database.url())
        .await
        .run(async |fixture| exercise_check_cost(fixture).await)
        .await;
}
