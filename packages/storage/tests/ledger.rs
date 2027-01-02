use azami_formation::{
    DeliveryDeferralReason, DeliveryId, DeliveryInputBinding, DeliveryNonSubmissionReport,
    FormationDefinition, MemberId, Report, ReportId, ReportKind, RoleId, Run, RunEvent, RunId,
    RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange, Task, TaskId,
};
use azami_storage::{
    DeliveryReofferReservation, InputExpiryOutcome, LedgerActor, LedgerCommandResult, LedgerError,
    MemberRebind, MigrationMode, NewLedgerEvent, RebindAuthority, RebindDelivery, RebindOutcome,
    SeatingAdmission, Storage, TaskOfferChecks,
};
use sqlx::{Connection, PgConnection, SqliteConnection};

trait AsStorage {
    fn as_storage(&self) -> &Storage;
}

impl AsStorage for Storage {
    fn as_storage(&self) -> &Storage {
        self
    }
}

trait TestStorageExt: AsStorage {
    async fn append_worker_delivery_evidence(
        &self,
        entry: &NewLedgerEvent,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_worker_delivery_evidence_for_offer(entry, None, confirm_connection)
            .await
    }

    async fn append_worker_delivery_evidence_for_offer(
        &self,
        entry: &NewLedgerEvent,
        generation: Option<&str>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_worker_delivery_evidence_with_reference(
                entry,
                generation,
                None,
                false,
                (false, None, None),
                confirm_connection,
            )
            .await
    }

    async fn append_task_delivery(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        mut reserve: impl FnMut(&SeatBinding) -> Result<String, DeliveryDeferralReason> + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_task_fenced_delivery(entry, expected, |destination, previous| {
            if previous.is_some() {
                return Err(DeliveryDeferralReason::WorkerUnavailable);
            }
            reserve(destination).map(|generation| (generation, false))
        })
        .await
    }

    async fn append_task_fenced_delivery(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        reserve: impl FnMut(
            &SeatBinding,
            Option<&str>,
        ) -> Result<(String, bool), DeliveryDeferralReason>
        + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_task_fenced_delivery_ordered(
                entry,
                expected,
                TaskOfferChecks::default(),
                reserve,
            )
            .await
    }

    async fn append_bound_member_report(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        body: &str,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_member_report_with_notification(entry, expected, body, None)
            .await
            .map(|(result, _)| result)
    }

    async fn append_task_close(
        &self,
        entry: &NewLedgerEvent,
        expected: &SeatBinding,
        confirm_lease: impl Fn(&DeliveryId, i64, i64, i64) -> Result<(), LedgerError> + Sync,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_task_close_with_admission(entry, expected, confirm_lease, None)
            .await
    }

    async fn append_run_end(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: &SeatBinding,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_run_end_with_admission(entry, actor, expected, None, None)
            .await
    }

    async fn append_task_cancellation(
        &self,
        entry: &NewLedgerEvent,
        actor: &SeatingActor,
        expected: &SeatBinding,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_task_cancellation_with_admission(entry, actor, expected, None)
            .await
    }

    async fn append_seating_command(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.append_seating_command_with_intent(
            entries,
            actor,
            expected_revision,
            None,
            binding_is_current,
        )
        .await
    }

    async fn append_seating_command_with_intent(
        &self,
        entries: &[NewLedgerEvent],
        actor: &SeatingActor,
        expected_revision: Option<&[usize]>,
        intent_digest: Option<[u8; 32]>,
        binding_is_current: impl FnMut(&SeatBinding) -> bool + Send,
    ) -> Result<LedgerCommandResult, LedgerError> {
        self.as_storage()
            .append_seating_with_notice(
                entries,
                actor,
                expected_revision,
                intent_digest,
                SeatingAdmission::new(binding_is_current),
                None,
            )
            .await
    }

    async fn append_worker_delivery_deferral(
        &self,
        delivery: &DeliveryId,
        worker: (&str, &str),
        reason: DeliveryDeferralReason,
        occurred_at: i64,
        non_submission: Option<DeliveryNonSubmissionReport<'_>>,
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        self.as_storage()
            .append_worker_deferral_with_credential(
                delivery,
                worker,
                reason,
                occurred_at,
                (non_submission, None, None, None),
                confirm_connection,
            )
            .await
            .map(|recorded| recorded.map(|(event, _)| event))
    }

    async fn append_delivery_input_admission(
        &self,
        delivery: &DeliveryId,
        node: &str,
        binding: DeliveryInputBinding<'_>,
        timing: (i64, i64),
        confirm_connection: impl FnOnce() -> Result<(), LedgerError> + Send,
    ) -> Result<Option<String>, LedgerError> {
        self.as_storage()
            .append_delivery_input_with_credential(delivery, node, binding, timing, None, |_| {
                confirm_connection()
            })
            .await
            .map(|admission| admission.map(|admission| admission.event_id))
    }

    async fn rebind_member<G: Send + 'static>(
        &self,
        request: MemberRebind<'_>,
        authority: RebindAuthority<'_>,
        confirm: impl AsyncFnOnce(SeatBinding) -> Result<(G, Result<(), LedgerError>), LedgerError>,
    ) -> Result<RebindOutcome, LedgerError> {
        self.as_storage()
            .rebind_member_with_delivery(
                request,
                authority,
                RebindDelivery::Native,
                async |binding, _| {
                    let (guard, checked) = confirm(binding).await?;
                    Ok((guard, checked.map(|()| None)))
                },
            )
            .await
    }
}

impl TestStorageExt for Storage {}

const LEGACY_READER_EVENTS: &[(&str, i64)] = &[
    ("run_started_with_name", 1),
    ("run_started_with_communication", 1),
    ("seating_plan_applied", 1),
    ("member_seated_with_actor", 1),
    ("delivery_registered", 1),
    ("delivery_deferred", 1),
    ("delivery_offer_reserved", 1),
    ("delivery_session_bound", 1),
    ("delivery_receipt_recorded", 1),
];

struct Fixture {
    _directory: tempfile::TempDir,
    storage: Storage,
    run: RunId,
    operator: SeatingActor,
    lead: MemberId,
    worker: MemberId,
    lead_binding: SeatBinding,
    worker_binding: SeatBinding,
}

impl Fixture {
    fn coordinator(&self) -> SeatingActor {
        self.coordinator_at(&self.lead_binding)
    }

    fn coordinator_at(&self, seat: &SeatBinding) -> SeatingActor {
        SeatingActor::Member {
            member: self.lead.clone(),
            role: RoleId("coordinator".into()),
            session_id: seat.session_id.clone(),
        }
    }

    async fn new() -> Self {
        Self::with_reader_support(None).await
    }

    async fn with_reader_support(legacy: Option<&[(&str, i64)]>) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger.sqlite");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        if let Some(additional) = legacy {
            let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
                .await
                .unwrap();
            let mut supported = LEGACY_READER_EVENTS.to_vec();
            supported.extend_from_slice(additional);
            sqlx::query(
                "INSERT INTO azami_ledger_readers (id, expires_at, readable_events)
                 VALUES ('old-reader', 9223372036854775807, ?)",
            )
            .bind(serde_json::to_string(&supported).unwrap())
            .execute(&mut connection)
            .await
            .unwrap();
        }
        Self::with_storage(directory, storage).await
    }

    async fn with_storage(directory: tempfile::TempDir, storage: Storage) -> Self {
        Self::with_run(directory, storage, RunId("run".into())).await
    }

    async fn with_run(directory: tempfile::TempDir, storage: Storage, run: RunId) -> Self {
        Self::with_worker_binding(directory, storage, run, binding("worker")).await
    }

    async fn with_worker_binding(
        directory: tempfile::TempDir,
        storage: Storage,
        run: RunId,
        worker_binding: SeatBinding,
    ) -> Self {
        let _reader = storage.register_ledger_reader().await.unwrap();
        let fixture = Self {
            _directory: directory,
            storage,
            run,
            operator: SeatingActor::Operator {
                operator_id: "operator".into(),
            },
            lead: MemberId("lead".into()),
            worker: MemberId("worker".into()),
            lead_binding: binding("lead"),
            worker_binding,
        };
        let start = RunStart {
            definition: FormationDefinition::from_toml(
                "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n[[roles]]\nid = 'former'\n",
            ).unwrap(),
            definition_digest: "fixture-digest".into(),
            azami_version: env!("CARGO_PKG_VERSION").into(),
            policy_version: "1".into(),
            enrolled_create: None,
        };
        let initial = [
            fixture.event(
                "start",
                "start",
                LedgerActor::default(),
                RunTransition::StartWithSeating {
                    name: None,
                    start: Box::new(start),
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: 2,
                },
            ),
            fixture.event(
                "start-lead",
                "start",
                LedgerActor::default(),
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: RoleId("coordinator".into()),
                    member: fixture.lead.clone(),
                    binding: fixture.lead_binding.clone(),
                }),
            ),
            fixture.event(
                "start-worker",
                "start",
                LedgerActor::default(),
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: RoleId("worker".into()),
                    member: fixture.worker.clone(),
                    binding: fixture.worker_binding.clone(),
                }),
            ),
        ];
        fixture
            .storage
            .append_seating_command(&initial, &fixture.operator, None, |_| true)
            .await
            .unwrap();
        fixture
    }

    fn sqlite_url(&self) -> String {
        format!(
            "sqlite://{}",
            self._directory.path().join("ledger.sqlite").display()
        )
    }

    fn event(
        &self,
        id: &str,
        command: &str,
        actor: LedgerActor,
        transition: RunTransition,
    ) -> NewLedgerEvent {
        NewLedgerEvent {
            event_id: id.into(),
            occurred_at: 1,
            source_at: None,
            node_id: None,
            command_id: Some(command.into()),
            causation_id: None,
            actor,
            event: RunEvent {
                run: self.run.clone(),
                transition,
            },
        }
    }

    fn create_task(&self) -> NewLedgerEvent {
        self.event(
            "assign",
            "assign",
            member_actor(&self.lead, "coordinator", &self.lead_binding),
            RunTransition::IssueTask {
                by: self.lead.clone(),
                task: Task {
                    id: TaskId("assignment".into()),
                    member: self.worker.clone(),
                    summary: "Check the example".into(),
                    touching: vec![],
                    acceptance: vec!["The example runs".into()],
                },
            },
        )
    }
}

async fn seed_worker(database_url: &str, origin: &str, digest: &[u8; 32]) {
    const INSERT: &str = "INSERT INTO azami_worker_registrations (node_id, origin, worker_digest)
        VALUES ('node', $1, $2)";
    if database_url.starts_with("sqlite:") {
        let mut connection = SqliteConnection::connect(database_url).await.unwrap();
        sqlx::query(INSERT)
            .bind(origin)
            .bind(digest.as_slice())
            .execute(&mut connection)
            .await
            .unwrap();
    } else {
        let mut connection = PgConnection::connect(database_url).await.unwrap();
        sqlx::query(INSERT)
            .bind(origin)
            .bind(digest.as_slice())
            .execute(&mut connection)
            .await
            .unwrap();
    }
}

fn binding(name: &str) -> SeatBinding {
    SeatBinding {
        window_id: None,
        node_id: "node".into(),
        pane_id: format!("pane-{name}"),
        session_id: format!("session-{name}"),
    }
}

#[tokio::test]
async fn sqlite_task_notice_rechecks_current_delivery() {
    task_notice_rechecks_current_delivery(Fixture::new().await, None).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_notice_rechecks_current_delivery() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let mut control = PgConnection::connect(url).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_task_notice_recheck")
        .execute(&mut control)
        .await
        .unwrap();
    let mut isolated = url::Url::parse(url).unwrap();
    isolated
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_task_notice_recheck");
    let storage = Storage::connect(isolated.as_str()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let fixture = Fixture::with_run(
        tempfile::tempdir().unwrap(),
        storage,
        RunId("task-notice-recheck".into()),
    )
    .await;
    task_notice_rechecks_current_delivery(fixture, Some(isolated.as_str())).await;
}

async fn task_notice_rechecks_current_delivery(f: Fixture, pg_url: Option<&str>) {
    use azami_formation::{
        DeliveryDeferralReason as Reason, DeliveryReceiptRecord, DeliveryReceiptSource,
        DeliveryReceiptStage, DeliveryRecoveryOutcome as Outcome,
    };
    use azami_storage::messages::{DirectMessageOutcome, DirectWindowKind};

    let node = &f.lead_binding.node_id;
    let origin = "http://127.0.0.1:7413";
    let credential = [32; 32];
    azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, node, origin, &credential)
        .await
        .unwrap();
    let window = "task-notice-coordinator";
    f.storage
        .remember_direct_window(
            node,
            &f.lead_binding.pane_id,
            &f.lead_binding.session_id,
            window,
        )
        .await
        .unwrap();

    for (command, reason) in [
        ("terminal", Reason::BindingChanged),
        ("cancelled", Reason::BindingChanged),
        ("recovered", Reason::ObservationUnavailable),
        ("temporary", Reason::ObservationUnavailable),
    ] {
        let mut entry = f.create_task();
        entry.event_id = command.into();
        entry.command_id = Some(command.into());
        entry.occurred_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
            .try_into()
            .unwrap();
        let RunTransition::IssueTask { task, .. } = &mut entry.event.transition else {
            unreachable!();
        };
        task.id = TaskId(format!("task:{command}"));
        // Replaying a successful create must never register another notice.
        for _ in 0..2 {
            f.storage
                .append_task_fenced_delivery(&entry, &f.lead_binding, |_, _| Err(reason))
                .await
                .unwrap();
        }
    }
    let waiting = async || {
        let waiting = f
            .storage
            .waiting_direct_messages_for_window(node, Some(&f.lead_binding.pane_id), Some(window))
            .await
            .unwrap();
        assert!(waiting.malformed.is_empty());
        waiting
            .ready
            .into_iter()
            .map(|row| row.delivery_id)
            .collect::<Vec<_>>()
    };
    let terminal = "non-delivery:task-notice:task:terminal";
    let recovered = "non-delivery:task-notice:task:recovered";
    let cancelled = "non-delivery:task-notice:task:cancelled";
    assert_eq!(waiting().await, [terminal, cancelled]);
    // A queued notice can outlive the failure that caused it. Seed only the
    // queued row, then drive recovery and the Receipt through the real Ledger.
    let stale_notice = "INSERT INTO azami_direct_deliveries
        (delivery_id, kind, team_id, member_id, event_sequence, notice_body)
        SELECT $1, 'non_delivery', run_id, $2, sequence, ''
        FROM azami_ledger_events WHERE run_id = $3 AND event_id = 'recovered'";
    if let Some(url) = pg_url {
        let mut connection = PgConnection::connect(url).await.unwrap();
        sqlx::query(stale_notice)
            .bind(recovered)
            .bind(&f.lead.0)
            .bind(&f.run.0)
            .execute(&mut connection)
            .await
            .unwrap();
    } else {
        let mut connection = SqliteConnection::connect(&format!(
            "sqlite://{}",
            f._directory.path().join("ledger.sqlite").display()
        ))
        .await
        .unwrap();
        sqlx::query(stale_notice)
            .bind(recovered)
            .bind(&f.lead.0)
            .bind(&f.run.0)
            .execute(&mut connection)
            .await
            .unwrap();
    }
    assert_eq!(waiting().await, [terminal, cancelled, recovered]);
    let claim = async |notice: &str| {
        f.storage
            .claim_direct_offer_with_body(
                notice,
                node,
                (
                    Some(&f.lead_binding.pane_id),
                    window,
                    &f.lead_binding.session_id,
                ),
                (&f.lead, DirectWindowKind::Adapter),
                "3a303120",
                false,
            )
            .await
            .unwrap()
    };

    let cancel = f.event(
        "task-notice-cancel",
        "task-notice-cancel",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("task:cancelled".into()),
            reason: "Withdrawn".into(),
        },
    );
    f.storage
        .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    assert!(claim(cancelled).await.is_none());

    let (_, candidates) = f
        .storage
        .deferred_delivery_candidates(
            node,
            "replacement-generation",
            None,
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    let candidate = candidates
        .iter()
        .find(|candidate| candidate.task.id.0 == "task:recovered")
        .unwrap();
    let (successor, _) = f
        .storage
        .recover_deferred_delivery(
            candidate,
            Outcome::Ready,
            "replacement",
            (origin, &credential),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert!(
        claim(recovered).await.is_none(),
        "recovery alone supersedes the notice"
    );
    let mut receipt = f.event(
        "task-notice-received",
        "task-notice-received",
        LedgerActor::default(),
        RunTransition::RecordDeliveryReceipt {
            delivery: successor.unwrap(),
            receipt: DeliveryReceiptRecord {
                event_id: "task-notice-received".into(),
                occurred_at: 2,
                source_at: None,
                stage: DeliveryReceiptStage::Received,
                source: DeliveryReceiptSource::Worker,
                after_run_end: false,
            },
            hook_evidence: None,
            owned_evidence: None,
        },
    );
    receipt.node_id = Some(node.clone());
    receipt.occurred_at = 2;
    f.storage
        .append_worker_delivery_evidence(&receipt, || Ok(()))
        .await
        .unwrap();
    assert!(claim(recovered).await.is_none());

    let candidate = candidates
        .iter()
        .find(|candidate| candidate.task.id.0 == "task:temporary")
        .unwrap();
    let (_, wake) = f
        .storage
        .recover_deferred_delivery(
            candidate,
            Outcome::UnsupportedRuntime,
            "replacement",
            (origin, &credential),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(wake.unwrap().member, f.lead);
    let (_, _, body, _) = claim("non-delivery:task-notice:task:temporary")
        .await
        .unwrap();
    assert!(body.unwrap().contains("does not support this delivery"));

    let (old_reference, retry, body, _) = claim(terminal).await.unwrap();
    assert!(!retry);
    let body = body.unwrap();
    assert!(body.contains("seated conversation changed"));
    assert!(body.contains("azami member move --team="));
    f.storage
        .record_direct_message_outcome(
            terminal,
            node,
            (window, None),
            (origin, &credential),
            DirectMessageOutcome::NotHandedOff("Stopped before input."),
        )
        .await
        .unwrap();
    let (reference, retry, _, _) = claim(terminal).await.unwrap();
    assert!(
        !retry,
        "a definitive pre-input rejection can be offered again"
    );
    assert_eq!(reference, old_reference);
    let (reference, retry, _, _) = claim(terminal).await.unwrap();
    assert!(retry, "a lost outcome only permits reconciliation");
    assert_eq!(reference, old_reference);
    assert!(
        !waiting()
            .await
            .iter()
            .any(|id| id == cancelled || id == recovered)
    );

    let next = MemberId("next-coordinator".into());
    let next_seat = binding("next-coordinator");
    let change = SeatingChange::Transfer {
        role: RoleId("coordinator".into()),
        outgoing: f.lead.clone(),
        successor: next.clone(),
        binding: next_seat.clone(),
        tasks: vec![],
    };
    let rows = f.storage.read_run_events(&f.run).await.unwrap();
    let events = rows
        .into_iter()
        .map(|row| row.entry.event)
        .collect::<Vec<_>>();
    let revision = Run::replay(&events)
        .unwrap()
        .seating_revision(std::slice::from_ref(&change));
    f.storage
        .append_seating_command(
            &[
                f.event(
                    "next-lead",
                    "next-lead",
                    LedgerActor::default(),
                    RunTransition::SeatingPlanApplied { entries: 1 },
                ),
                f.event(
                    "next-lead-seat",
                    "next-lead",
                    LedgerActor::default(),
                    RunTransition::ChangeSeat(change),
                ),
            ],
            &f.operator,
            Some(&revision),
            |_| true,
        )
        .await
        .unwrap();
    assert!(claim(terminal).await.is_none());
    let next_window = "next-coordinator-window";
    f.storage
        .remember_direct_window(node, &next_seat.pane_id, &next_seat.session_id, next_window)
        .await
        .unwrap();
    let (next_reference, retry) = f
        .storage
        .claim_direct_offer(
            terminal,
            node,
            next_window,
            &next_seat.session_id,
            &next,
            &old_reference,
        )
        .await
        .unwrap()
        .unwrap();
    assert_ne!(next_reference, old_reference);
    assert!(!retry, "the new coordinator receives a fresh offer");
    assert_eq!(
        f.storage
            .record_direct_message_outcome(
                terminal,
                node,
                (window, None),
                (origin, &credential),
                DirectMessageOutcome::HandedOff,
            )
            .await
            .unwrap(),
        (false, None, false),
    );
    assert_eq!(
        f.storage
            .record_direct_message_outcome(
                terminal,
                node,
                (next_window, None),
                (origin, &credential),
                DirectMessageOutcome::HandedOff,
            )
            .await
            .unwrap(),
        (true, None, false),
    );
}

#[tokio::test]
async fn sqlite_task_deferral_records_one_notice_for_the_coordinator() {
    task_deferral_notice(Fixture::new().await).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_task_deferral_records_one_notice_for_the_coordinator() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url();
    let mut control = PgConnection::connect(url).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_task_deferral_notice")
        .execute(&mut control)
        .await
        .unwrap();
    let mut isolated = url::Url::parse(url).unwrap();
    isolated
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_task_deferral_notice");
    let storage = Storage::connect(isolated.as_str()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let fixture = Fixture::with_run(
        tempfile::tempdir().unwrap(),
        storage,
        RunId("task-deferral-notice".into()),
    )
    .await;
    task_deferral_notice(fixture).await;
}

async fn task_deferral_notice(fixture: Fixture) {
    use azami_formation::DeliveryDeferralReason;

    let mut entry = fixture.create_task();
    entry.event_id = "notice-fixture-task".into();
    entry.command_id = Some("notice-fixture-task".into());
    let RunTransition::IssueTask { task, .. } = &mut entry.event.transition else {
        unreachable!("fixture issues a Task");
    };
    task.member = fixture.lead.clone();
    entry.occurred_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap();
    let delivery = DeliveryId("delivery:notice-fixture-task".into());
    for _ in 0..2 {
        let created = fixture
            .storage
            .append_task_fenced_delivery(&entry, &fixture.lead_binding, |_, _| {
                Err(DeliveryDeferralReason::BindingChanged)
            })
            .await
            .unwrap();
        assert_eq!(
            created.projection.delivery_deferral_reason(&delivery),
            Some(DeliveryDeferralReason::BindingChanged)
        );
        let states = created.projection.delivery_recovery_summaries();
        let [state] = states.as_slice() else {
            panic!("expected the Task delivery state in the inbox");
        };
        assert_eq!(state.current_delivery_id, delivery.0);
        assert_eq!(state.reason_code, "binding_changed");
    }
    fixture
        .storage
        .remember_direct_window(
            &fixture.lead_binding.node_id,
            &fixture.lead_binding.pane_id,
            &fixture.lead_binding.session_id,
            "coordinator-window",
        )
        .await
        .unwrap();
    let waiting = fixture
        .storage
        .waiting_direct_messages_for_window(
            &fixture.lead_binding.node_id,
            Some(&fixture.lead_binding.pane_id),
            Some("coordinator-window"),
        )
        .await
        .unwrap();
    assert!(waiting.malformed.is_empty());
    let [notice] = waiting.ready.as_slice() else {
        panic!("expected one sender notice, found {}", waiting.ready.len());
    };
    assert_eq!(notice.delivery_id, "non-delivery:task-notice:assignment");
    assert_eq!(notice.recipient.member, fixture.lead);
    let claim = async |window: &str, binding: &SeatBinding| {
        fixture
            .storage
            .claim_direct_offer_with_body(
                &notice.delivery_id,
                &binding.node_id,
                (Some(&binding.pane_id), window, &binding.session_id),
                (
                    &fixture.lead,
                    azami_storage::messages::DirectWindowKind::Adapter,
                ),
                "3a303120",
                false,
            )
            .await
            .unwrap()
    };
    fixture.storage.lose_next_prepared_commit_acknowledgement();
    let (_, retry, body, _) = claim("coordinator-window", &fixture.lead_binding)
        .await
        .unwrap();
    assert!(!retry);
    let body = body.unwrap();
    assert!(body.contains("seated conversation changed"));
    assert!(body.contains("azami member move --team="));

    let origin = "http://127.0.0.1:7413";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &fixture.storage,
        &fixture.lead_binding.node_id,
        origin,
        &[32; 32],
    )
    .await
    .unwrap();
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, previous) = fixture
        .storage
        .read_rebind_placement(&fixture.run, &authority, &fixture.lead)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: "verified-next-conversation".into(),
        ..fixture.lead_binding.clone()
    };
    let outcome = fixture
        .storage
        .rebind_member(
            azami_storage::MemberRebind {
                run: &fixture.run,
                member: &fixture.lead,
                previous_placement: &previous,
                destination: &destination,
                binding_revision: "verified-next-revision",
                command_id: "notice-fixture-rebind",
                occurred_at: entry.occurred_at + 1,
            },
            authority,
            |_| async { Ok(((), Ok(()))) },
        )
        .await
        .unwrap();
    let [(task, rebound)] = outcome.continued.as_slice() else {
        panic!("expected the Task that was deferred before admission");
    };
    assert_eq!(task.0, "assignment");
    let records = fixture.storage.read_run_events(&fixture.run).await.unwrap();
    assert!(records.iter().any(|row| {
        row.entry.event_id == rebound.0
            && row.schema_version == 2
            && matches!(
                row.entry.event.transition,
                RunTransition::RegisterReboundDelivery {
                    before_admission: true,
                    ..
                }
            )
    }));
    let (_, candidates) = fixture
        .storage
        .deferred_delivery_candidates(
            &destination.node_id,
            "replacement-generation",
            None,
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    let candidate = candidates
        .iter()
        .find(|candidate| &candidate.delivery == rebound)
        .unwrap();
    assert_eq!(candidate.destination, destination);
    let (recorded, _) = fixture
        .storage
        .recover_deferred_delivery(
            candidate,
            azami_formation::DeliveryRecoveryOutcome::Ready,
            "new",
            (origin, &[32; 32]),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(recorded.as_ref(), Some(rebound));
    fixture
        .storage
        .remember_direct_window(
            &destination.node_id,
            &destination.pane_id,
            &destination.session_id,
            "current-window",
        )
        .await
        .unwrap();
    assert!(claim("current-window", &destination).await.is_none());

    use azami_formation::{DeliveryReceiptRecord, DeliveryReceiptSource, DeliveryReceiptStage};
    let mut receipt = fixture.event(
        "rebound-received",
        "rebound-received",
        LedgerActor::default(),
        RunTransition::RecordDeliveryReceipt {
            delivery: rebound.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "rebound-received".into(),
                occurred_at: 1,
                source_at: None,
                stage: DeliveryReceiptStage::Received,
                source: DeliveryReceiptSource::Worker,
                after_run_end: false,
            },
            hook_evidence: None,
            owned_evidence: None,
        },
    );
    receipt.node_id = Some(destination.node_id.clone());
    fixture
        .storage
        .append_worker_delivery_evidence(&receipt, || Ok(()))
        .await
        .unwrap();
    assert!(claim("current-window", &destination).await.is_none());
}

fn member_actor(member: &MemberId, role: &str, binding: &SeatBinding) -> LedgerActor {
    LedgerActor {
        expected_placement_event: None,
        member: Some(member.clone()),
        role: Some(RoleId(role.into())),
        session_id: Some(binding.session_id.clone()),
    }
}

#[tokio::test]
async fn rejects_stale_member_bindings_for_new_assign_and_report_writes() {
    let f = Fixture::new().await;
    let create_task = f.create_task();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let wrong_node = SeatBinding {
        window_id: None,
        node_id: "other-node".into(),
        ..f.lead_binding.clone()
    };
    assert_eq!(
        f.storage
            .append_bound_member_command(&create_task, &wrong_node)
            .await,
        Err(LedgerError::SeatBindingChanged),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let assigned = f
        .storage
        .append_bound_member_command(&create_task, &f.lead_binding)
        .await
        .unwrap();

    let report = f.event(
        "report",
        "report",
        member_actor(&f.worker, "worker", &f.worker_binding),
        RunTransition::RecordReport {
            task: TaskId("assignment".into()),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: f.worker.clone(),
            },
        },
    );
    let replacement = MemberId("replacement".into());
    let replacement_binding = binding("replacement");
    let changes = [SeatingChange::Transfer {
        role: RoleId("worker".into()),
        outgoing: f.worker.clone(),
        successor: replacement.clone(),
        binding: replacement_binding.clone(),
        tasks: vec![TaskId("assignment".into())],
    }];
    let mut transfer = changes[0].clone();
    let SeatingChange::Transfer { tasks, .. } = &mut transfer else {
        unreachable!()
    };
    tasks.clear();
    let entries = [
        f.event(
            "transfer",
            "transfer",
            LedgerActor::default(),
            RunTransition::SeatingPlanApplied { entries: 2 },
        ),
        f.event(
            "change",
            "transfer",
            LedgerActor::default(),
            RunTransition::ChangeSeat(transfer),
        ),
        f.event(
            "handover",
            "transfer",
            LedgerActor::default(),
            RunTransition::SeatingHandover {
                task: TaskId("assignment".into()),
                successor: replacement.clone(),
                by: None,
            },
        ),
    ];
    f.storage
        .append_seating_command(
            &entries,
            &f.operator,
            Some(&assigned.projection.seating_revision(&changes)),
            |_| true,
        )
        .await
        .unwrap();
    let transferred = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "fixture report")
            .await,
        Err(LedgerError::SeatBindingChanged),
    );
    assert_eq!(
        f.storage.read_run_events(&f.run).await.unwrap(),
        transferred
    );

    let successor_report = f.event(
        "successor-report",
        "successor-report",
        member_actor(&replacement, "worker", &replacement_binding),
        RunTransition::RecordReport {
            task: TaskId("assignment".into()),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: replacement,
            },
        },
    );
    f.storage
        .append_bound_member_report(&successor_report, &replacement_binding, "fixture report")
        .await
        .unwrap();
}

#[tokio::test]
async fn end_requires_the_current_coordinator() {
    let f = Fixture::new().await;
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let assignee = SeatingActor::Member {
        member: f.worker.clone(),
        role: RoleId("worker".into()),
        session_id: f.worker_binding.session_id.clone(),
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    for (actor, binding) in [
        (&f.operator, &f.lead_binding),
        (&assignee, &f.worker_binding),
    ] {
        assert_eq!(
            f.storage.append_run_end(&end, actor, binding).await,
            Err(LedgerError::RunActorRequired),
        );
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    }

    let ended = f
        .storage
        .append_run_end(&end, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    assert!(ended.projection.is_ended());
    let another_end = f.event(
        "another-end",
        "another-end",
        LedgerActor::default(),
        RunTransition::End,
    );
    assert_eq!(
        f.storage
            .append_run_end(&another_end, &f.coordinator(), &f.lead_binding)
            .await,
        Err(LedgerError::RunEnded),
    );
}

#[tokio::test]
async fn ends_once_with_tagged_provenance_and_preserves_the_command_result() {
    let f = Fixture::new().await;
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let actor = f.coordinator();
    let wrong_pane = SeatBinding {
        window_id: None,
        pane_id: "other-pane".into(),
        ..f.lead_binding.clone()
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage.append_run_end(&end, &actor, &wrong_pane).await,
        Err(LedgerError::SeatBindingChanged),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let ended = f
        .storage
        .append_run_end(&end, &actor, &f.lead_binding)
        .await
        .unwrap();
    assert!(ended.projection.is_ended());
    let records = f.storage.read_run_events(&f.run).await.unwrap();
    let last = records.last().unwrap();
    assert_eq!(last.schema_version, 1);
    assert_eq!(last.seating_actor, Some(actor.clone()));
    assert_eq!(records.len(), before.len() + 1);
    assert_eq!(
        f.storage
            .append_run_end(&end, &actor, &f.lead_binding)
            .await
            .unwrap(),
        ended
    );
    assert_eq!(
        f.storage
            .append_bound_member_command(&f.create_task(), &f.lead_binding)
            .await,
        Err(LedgerError::RunEnded),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), records);
}

#[tokio::test]
async fn canceled_assignment_rejects_input_and_replacement_offers() {
    use azami_formation::{DeliveryId, DeliveryInputBinding, TransitionError};

    let f = Fixture::new().await;
    let origin = "https://fixture.invalid";
    let worker = [2; 32];
    seed_worker(&f.sqlite_url(), origin, &worker).await;
    let task = f.create_task();
    let issued = f
        .storage
        .append_task_fenced_delivery(&task, &f.lead_binding, |_, previous| {
            assert_eq!(previous, None);
            Ok(("original".into(), true))
        })
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
    let offers = f
        .storage
        .scan_delivery_recovery(
            "node",
            "replacement",
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap()
        .reoffers;
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].delivery, delivery);
    let candidate = &offers[0];

    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.worker_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("fixture-native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    f.storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("original"), || Ok(()))
        .await
        .unwrap();
    let cancel = f.event(
        "cancel",
        "cancel",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("assignment".into()),
            reason: "Work is no longer needed".into(),
        },
    );
    f.storage
        .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    let canceled = f.storage.read_run_events(&f.run).await.unwrap();

    assert_eq!(
        f.storage
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "original",
                    expected_session_id: &f.worker_binding.session_id,
                    bind_event_id: "bind",
                },
                (60_000, 0),
                || Ok(()),
            )
            .await,
        Err(LedgerError::DeliveryTransition(TransitionError::TaskClosed))
    );

    let offers = f
        .storage
        .scan_delivery_recovery(
            "node",
            "replacement",
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap()
        .reoffers;
    assert!(offers.is_empty());
    assert_eq!(
        f.storage
            .reserve_delivery_reoffer(candidate, "replacement", (origin, &worker), None, || {
                panic!("the stale candidate must be rejected before checking its binding")
            },)
            .await
            .unwrap(),
        DeliveryReofferReservation::Obsolete
    );
    let replay = f
        .storage
        .append_task_fenced_delivery(&task, &f.lead_binding, |_, _| {
            panic!("a canceled Assignment must not reserve a replacement offer")
        })
        .await
        .unwrap();
    assert_eq!(replay.sequences, issued.sequences);
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), canceled);
}

#[tokio::test]
async fn cancellation_waits_for_compatible_readers_and_records_the_verified_actor() {
    let f = Fixture::with_reader_support(Some(&[])).await;
    f.storage
        .append_bound_member_command(&f.create_task(), &f.lead_binding)
        .await
        .unwrap();
    let cancel = f.event(
        "cancel",
        "cancel",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("assignment".into()),
            reason: "Work is no longer needed".into(),
        },
    );
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
            .await,
        Err(LedgerError::EventKindUnavailable),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

    let path = f._directory.path().join("ledger.sqlite");
    let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
        .execute(&mut connection)
        .await
        .unwrap();
    let _reader = f.storage.register_ledger_reader().await.unwrap();
    let result = f
        .storage
        .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    let recorded = &events[events.len() - 2];
    assert_eq!(events.len(), before.len() + 2);
    assert_eq!(recorded.schema_version, 1);
    assert_eq!(recorded.seating_actor.as_ref(), Some(&f.coordinator()));
    assert_eq!(recorded.entry.event, cancel.event);
    assert_eq!(
        f.storage
            .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
            .await
            .unwrap(),
        result,
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), events);
}

#[tokio::test]
async fn coordinator_cannot_end_while_an_assignment_is_open() {
    let f = Fixture::new().await;
    f.storage
        .append_bound_member_command(&f.create_task(), &f.lead_binding)
        .await
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    assert_eq!(
        f.storage
            .append_run_end(&end, &f.coordinator(), &f.lead_binding)
            .await,
        Err(LedgerError::RunHasOpenTasks),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
}

#[tokio::test]
async fn assignment_creation_and_termination_cannot_both_commit() {
    let f = Fixture::new().await;
    let initial = f.storage.read_run_events(&f.run).await.unwrap();
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let create_task = f.create_task();
    let coordinator = f.coordinator();
    let (assigned, ended) = tokio::join!(
        f.storage
            .append_bound_member_command(&create_task, &f.lead_binding),
        f.storage
            .append_run_end(&end, &coordinator, &f.lead_binding),
    );
    let recorded = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(recorded.len(), initial.len() + 1);
    let last = recorded.last().unwrap();
    match (assigned, ended) {
        (Ok(_), Err(LedgerError::RunHasOpenTasks)) => {
            assert!(matches!(
                last.entry.event.transition,
                RunTransition::IssueTask { .. }
            ));
        }
        (Err(LedgerError::RunEnded), Ok(result)) => {
            assert!(result.projection.is_ended());
            assert_eq!(last.seating_actor, Some(f.operator));
        }
        other => panic!("the competing commands must serialize, got {other:?}"),
    }
}

enum ReportContractConnection {
    Sqlite(SqliteConnection),
    Postgres(PgConnection),
}

impl ReportContractConnection {
    async fn body_count(&mut self) -> i64 {
        self.count("SELECT COUNT(*) FROM azami_report_content")
            .await
    }

    async fn count(&mut self, query: &'static str) -> i64 {
        match self {
            Self::Sqlite(connection) => sqlx::query_scalar(query)
                .fetch_one(connection)
                .await
                .unwrap(),
            Self::Postgres(connection) => sqlx::query_scalar(query)
                .fetch_one(connection)
                .await
                .unwrap(),
        }
    }

    async fn execute(&mut self, sqlite: &'static str, postgres: &'static str) {
        match self {
            Self::Sqlite(connection) => {
                sqlx::raw_sql(sqlite).execute(connection).await.unwrap();
            }
            Self::Postgres(connection) => {
                sqlx::raw_sql(postgres).execute(connection).await.unwrap();
            }
        }
    }
}

#[tokio::test]
async fn report_metadata_survives_expiration_and_retries_the_original_body() {
    let fixture = Fixture::new().await;
    let connection = SqliteConnection::connect(&format!(
        "sqlite://{}",
        fixture._directory.path().join("ledger.sqlite").display(),
    ))
    .await
    .unwrap();
    report_content_contract(fixture, ReportContractConnection::Sqlite(connection)).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_report_metadata_survives_expiration_and_retries_the_original_body() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    assert_eq!(
        azami_storage::Backend::from_url(&url).unwrap(),
        azami_storage::Backend::Postgres
    );
    let storage = Storage::connect(&url)
        .await
        .expect("connect to the isolated report contract database");
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let fixture = Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await;
    let connection = PgConnection::connect(&url)
        .await
        .expect("connect to the isolated report contract database");
    report_content_contract(fixture, ReportContractConnection::Postgres(connection)).await;
}

async fn report_content_contract(f: Fixture, mut connection: ReportContractConnection) {
    use std::time::{SystemTime, UNIX_EPOCH};

    f.storage
        .append_bound_member_command(&f.create_task(), &f.lead_binding)
        .await
        .unwrap();

    let make_report = |id: &str| {
        f.event(
            id,
            id,
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                task: TaskId("assignment".into()),
                report: Report {
                    id: ReportId(id.into()),
                    kind: ReportKind::Progress,
                    by: f.worker.clone(),
                },
            },
        )
    };
    let expired = f
        .storage
        .append_bound_member_report(&make_report("expired"), &f.worker_binding, "Expired text")
        .await
        .unwrap();
    connection
        .execute(
            "DELETE FROM azami_report_content",
            "DELETE FROM azami_report_content",
        )
        .await;
    let mut report = make_report("with-content");
    report.occurred_at = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let oversized = "é".repeat(32 * 1024 + 1);
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, &oversized)
            .await,
        Err(LedgerError::ReportBodyTooLarge),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let rejected_body = ["Bearer", "example-credential1234"].join(" ");
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, &rejected_body)
            .await,
        Err(LedgerError::ContainsSecret),
    );

    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "invalid\0body")
            .await,
        Err(LedgerError::InvalidCommand),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

    connection
        .execute(
            "CREATE TRIGGER reject_report_content BEFORE INSERT ON azami_report_content
             BEGIN SELECT RAISE(ABORT, 'simulated content write failure'); END",
            "CREATE FUNCTION reject_report_content() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'simulated content write failure'; END; $$;
             CREATE TRIGGER reject_report_content BEFORE INSERT ON azami_report_content
             FOR EACH ROW EXECUTE FUNCTION reject_report_content()",
        )
        .await;
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "valid body")
            .await,
        Err(LedgerError::Write),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    assert_eq!(connection.body_count().await, 0);
    connection
        .execute(
            "DROP TRIGGER reject_report_content",
            "DROP TRIGGER reject_report_content ON azami_report_content;
             DROP FUNCTION reject_report_content()",
        )
        .await;
    connection
        .execute(
            "CREATE TRIGGER reject_report_delivery BEFORE INSERT ON azami_direct_deliveries
             BEGIN SELECT RAISE(ABORT, 'simulated delivery write failure'); END",
            "CREATE FUNCTION reject_report_delivery() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'simulated delivery write failure'; END; $$;
             CREATE TRIGGER reject_report_delivery BEFORE INSERT ON azami_direct_deliveries
             FOR EACH ROW EXECUTE FUNCTION reject_report_delivery()",
        )
        .await;
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "valid body")
            .await,
        Err(LedgerError::Write),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    assert_eq!(connection.body_count().await, 0);
    connection
        .execute(
            "DROP TRIGGER reject_report_delivery",
            "DROP TRIGGER reject_report_delivery ON azami_direct_deliveries;
             DROP FUNCTION reject_report_delivery()",
        )
        .await;
    let body = "é".repeat(32 * 1024);
    let result = f
        .storage
        .append_bound_member_report(&report, &f.worker_binding, &body)
        .await
        .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(events[events.len() - 2].schema_version, 2);
    assert_eq!(events.last().unwrap().schema_version, 2);
    let bodies = f
        .storage
        .read_report_bodies(&f.run, &[expired.sequences[0], result.sequences[0]])
        .await
        .unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[&result.sequences[0]], body);
    let retry = f
        .storage
        .append_bound_member_report(&report, &f.worker_binding, &body)
        .await
        .unwrap();
    assert_eq!(retry.sequences, result.sequences);
    let waiting = f
        .storage
        .waiting_direct_messages(&f.lead_binding.node_id, Some(&f.lead_binding.pane_id))
        .await
        .unwrap();
    assert_eq!(waiting.len(), 1, "the saved report must queue one delivery");
    assert_eq!(waiting[0].body, body);

    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "changed body")
            .await,
        Err(LedgerError::CommandConflict),
    );
    assert_eq!(
        f.storage
            .append_bound_member_command(&report, &f.worker_binding)
            .await,
        Err(LedgerError::CommandConflict),
    );

    let foreign_run = RunId("another-run".into());
    assert!(
        f.storage
            .read_report_bodies(&foreign_run, &result.sequences)
            .await
            .unwrap()
            .is_empty()
    );
    connection
        .execute(
            "DELETE FROM azami_report_content",
            "DELETE FROM azami_report_content",
        )
        .await;
    assert!(
        f.storage
            .read_report_bodies(&f.run, &result.sequences)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, &body)
            .await
            .unwrap(),
        result
    );
    assert!(
        f.storage
            .read_report_bodies(&f.run, &result.sequences)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), events);

    if let ReportContractConnection::Sqlite(connection) = &mut connection {
        use sha2::{Digest, Sha256};

        // Reconstruct the stored bytes and digest from before NUL was rejected.
        let legacy_body = "legacy\0report";
        let sequence = result.sequences[0];
        sqlx::query(
            "UPDATE azami_ledger_events
             SET transition = json_set(transition, '$.body_sha256', ?)
             WHERE sequence = ?",
        )
        .bind(hex::encode(Sha256::digest(legacy_body.as_bytes())))
        .bind(sequence)
        .execute(&mut *connection)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO azami_report_content (event_sequence, body, redaction_state, retention_class)
             VALUES (?, ?, 'screened', 'report')",
        )
        .bind(sequence)
        .bind(legacy_body)
        .execute(&mut *connection)
        .await
        .unwrap();
        let bodies = f
            .storage
            .read_report_bodies(&f.run, &result.sequences)
            .await
            .unwrap();
        assert_eq!(bodies[&sequence], legacy_body);
        // A Server started on that Ledger has not kept the earlier digest.
        let restarted = Storage::connect(&format!(
            "sqlite://{}",
            f._directory.path().join("ledger.sqlite").display(),
        ))
        .await
        .unwrap();
        assert_eq!(
            restarted
                .append_bound_member_report(&report, &f.worker_binding, legacy_body)
                .await
                .unwrap(),
            result
        );
        assert_eq!(
            restarted
                .append_bound_member_report(&report, &f.worker_binding, "different\0report")
                .await,
            Err(LedgerError::CommandConflict),
        );
    }

    const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
    let mut expired = make_report("expired-content");
    expired.occurred_at = report.occurred_at - 31 * DAY_MS;
    let expired_result = f
        .storage
        .append_bound_member_report(&expired, &f.worker_binding, "expired body")
        .await
        .unwrap();
    let mut retained = make_report("retained-content");
    if let RunTransition::RecordReport { report, .. } = &mut retained.event.transition {
        report.kind = ReportKind::Result;
    }
    retained.occurred_at = report.occurred_at - 29 * DAY_MS;
    let retained_result = f
        .storage
        .append_bound_member_report(&retained, &f.worker_binding, "retained body")
        .await
        .unwrap();
    let sequences = [expired_result.sequences[0], retained_result.sequences[0]];
    assert!(
        f.storage
            .read_report_bodies(&f.run, &expired_result.sequences)
            .await
            .unwrap()
            .is_empty(),
        "an expired report should be hidden before physical deletion"
    );
    let direct = f
        .storage
        .waiting_direct_messages(&f.lead_binding.node_id, Some(&f.lead_binding.pane_id))
        .await
        .unwrap();
    assert!(!direct.iter().any(|item| item.body == "expired body"));
    let available = direct
        .iter()
        .find(|item| item.body == "retained body")
        .unwrap();
    assert_eq!(available.report.as_ref().unwrap().kind, ReportKind::Result);
    let before_purge = f.storage.read_run_events(&f.run).await.unwrap();
    let body_count = connection.body_count().await;
    assert_eq!(f.storage.purge_expired_report_bodies().await.unwrap(), 1);
    assert_eq!(connection.body_count().await, body_count - 1);
    assert_eq!(f.storage.purge_expired_report_bodies().await.unwrap(), 0);
    assert_eq!(
        f.storage.read_run_events(&f.run).await.unwrap(),
        before_purge
    );
    assert_eq!(
        f.storage
            .append_bound_member_report(&expired, &f.worker_binding, "expired body")
            .await
            .unwrap(),
        expired_result
    );
    assert_eq!(connection.body_count().await, body_count - 1);
    assert_eq!(
        f.storage
            .read_report_bodies(&f.run, &sequences)
            .await
            .unwrap(),
        [(sequences[1], "retained body".into())].into()
    );
    report_follows_coordinator(f, &mut connection).await;
}

#[tokio::test]
async fn reservation_waits_for_the_reader_to_support_capacity_deferral() {
    let f = Fixture::with_reader_support(Some(&[("delivery_fenced_offer_reserved", 2)])).await;
    let task = f.create_task();
    let reserve = || {
        f.storage
            .append_task_fenced_delivery(&task, &f.lead_binding, |_, _| {
                Ok(("active-worker".into(), true))
            })
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(reserve().await, Err(LedgerError::EventKindUnavailable));
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

    let path = f._directory.path().join("ledger.sqlite");
    let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
        .execute(&mut connection)
        .await
        .unwrap();
    let _reader = f.storage.register_ledger_reader().await.unwrap();

    let delivery = DeliveryId("delivery:assign".into());
    let result = reserve().await.unwrap();
    assert!(
        result
            .projection
            .task(&TaskId("assignment".into()))
            .is_some()
    );
    assert!(result.projection.delivery_is_pending(&delivery));
    assert_eq!(
        result.projection.fenced_delivery_generation(&delivery),
        Some("active-worker")
    );
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(events.len(), before.len() + 3);
    assert!(matches!(
        &events.last().unwrap().entry.event.transition,
        RunTransition::ReserveFencedDeliveryOffer {
            delivery: id,
            generation,
            previous_generation: None,
        } if id == &delivery && generation == "active-worker"
    ));
}

#[tokio::test]
async fn capacity_outcome_from_reservation_rolls_back_while_an_old_reader_is_live() {
    use azami_formation::{DeliveryDeferralReason, DeliveryId};

    let f = Fixture::with_reader_support(Some(&[])).await;
    let task = f.create_task();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_task_delivery(&task, &f.lead_binding, |_| Err(
                DeliveryDeferralReason::WorkerAtCapacity
            ),)
            .await,
        Err(LedgerError::EventKindUnavailable)
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

    let path = f._directory.path().join("ledger.sqlite");
    let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
        .execute(&mut connection)
        .await
        .unwrap();
    let _reader = f.storage.register_ledger_reader().await.unwrap();
    let outcome = f
        .storage
        .append_task_delivery(&task, &f.lead_binding, |_| {
            Err(DeliveryDeferralReason::WorkerAtCapacity)
        })
        .await
        .unwrap();
    assert!(
        !outcome
            .projection
            .delivery_is_pending(&DeliveryId("delivery:assign".into()))
    );
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert!(matches!(
        events.last().unwrap().entry.event.transition,
        RunTransition::DeferDelivery {
            reason: DeliveryDeferralReason::WorkerAtCapacity,
            ..
        }
    ));
}

#[tokio::test]
async fn legacy_bind_replays_but_cannot_admit_input_or_authorize_a_new_hook_receipt() {
    use azami_formation::{
        DeliveryHookEvidence, DeliveryId, DeliveryInputBinding, DeliveryReceiptRecord,
        DeliveryReceiptSource, DeliveryReceiptStage, Run, TransitionError,
    };

    let f = Fixture::new().await;
    f.storage
        .append_task_delivery(&f.create_task(), &f.lead_binding, |_| {
            Ok("generation".into())
        })
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
    let legacy = DeliveryHookEvidence {
        session_id: f.worker_binding.session_id.clone(),
        token_digest: [7; 32],
    };
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::native(legacy.clone(), None),
        },
    );
    bind.node_id = Some("node".into());
    f.storage.append_run_command(&[bind]).await.unwrap();
    let stored = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(stored.last().unwrap().schema_version, 1);
    assert!(matches!(
        stored.last().unwrap().entry.event.transition,
        RunTransition::BindDeliverySession {
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                native_session_id: None,
                ..
            },
            ..
        }
    ));

    assert!(matches!(
        f.storage
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: &f.worker_binding.session_id,
                    bind_event_id: "bind",
                },
                (60_000, 0),
                || Ok(()),
            )
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::InvalidReceiptEvidence
        ))
    ));

    let mut receipt = f.event(
        "hook",
        "hook",
        LedgerActor::default(),
        RunTransition::RecordDeliveryReceipt {
            delivery: delivery.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "hook".into(),
                occurred_at: 4,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(legacy),
        },
    );
    receipt.occurred_at = 4;
    receipt.node_id = Some("node".into());
    assert!(matches!(
        f.storage
            .append_worker_delivery_evidence(&receipt, || Ok(()))
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::InvalidReceiptEvidence
        ))
    ));
    let persisted = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(persisted.len(), stored.len());
    let mut events: Vec<_> = persisted.into_iter().map(|row| row.entry.event).collect();
    let run = Run::replay(&events).unwrap();
    assert!(run.delivery_is_pending(&delivery));
    assert!(run.delivery_receipts(&delivery).is_empty());

    // Replay still accepts receipts that were already recorded under the old
    // contract, without accepting those same facts as a new write.
    events.push(receipt.event);
    assert_eq!(
        Run::replay(&events)
            .unwrap()
            .delivery_receipts(&delivery)
            .len(),
        1
    );
}

#[tokio::test]
async fn native_bind_v2_waits_for_all_readers_to_support_the_new_version() {
    use azami_formation::DeliveryId;

    let f = Fixture::with_reader_support(Some(&[("delivery_capacity_deferred", 1)])).await;
    f.storage
        .append_task_delivery(&f.create_task(), &f.lead_binding, |_| {
            Ok("generation".into())
        })
        .await
        .unwrap();
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: DeliveryId("delivery:assign".into()),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.worker_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    assert!(matches!(
        f.storage
            .append_run_command(std::slice::from_ref(&bind))
            .await,
        Err(LedgerError::EventKindUnavailable)
    ));
    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display()
    ))
    .await
    .unwrap();
    sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
        .execute(&mut connection)
        .await
        .unwrap();
    let _reader = f.storage.register_ledger_reader().await.unwrap();
    f.storage
        .append_run_command(std::slice::from_ref(&bind))
        .await
        .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    let row = events.last().unwrap();
    assert_eq!(row.schema_version, 2);
    assert_eq!(row.entry.event, bind.event);
}

#[tokio::test]
async fn generation_expiring_while_waiting_for_the_writer_cannot_save_delivery_evidence() {
    use azami_formation::{
        DeliveryDeferralReason, DeliveryId, DeliveryReceiptRecord, DeliveryReceiptSource,
        DeliveryReceiptStage,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    let f = Fixture::new().await;
    f.storage
        .append_task_delivery(&f.create_task(), &f.lead_binding, |_| {
            Ok("generation".into())
        })
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.worker_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    let mut receipt = f.event(
        "receipt",
        "receipt",
        LedgerActor::default(),
        RunTransition::RecordDeliveryReceipt {
            delivery: delivery.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "receipt".into(),
                occurred_at: 3,
                source_at: None,
                stage: DeliveryReceiptStage::Received,
                source: DeliveryReceiptSource::Worker,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: None,
        },
    );
    receipt.node_id = Some("node".into());
    receipt.occurred_at = 3;

    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let mut lock = SqliteConnection::connect(&format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display(),
    ))
    .await
    .unwrap();
    for evidence in [Some(&bind), Some(&receipt), None] {
        sqlx::query("BEGIN IMMEDIATE")
            .execute(&mut lock)
            .await
            .unwrap();
        let current = AtomicBool::new(true);
        let confirm = || {
            if current.load(Ordering::Acquire) {
                Ok(())
            } else {
                Err(LedgerError::WorkerDeliveryConnectionExpired)
            }
        };
        let write = async {
            match evidence {
                Some(entry) => f
                    .storage
                    .append_worker_delivery_evidence(entry, confirm)
                    .await
                    .map(|_| ()),
                None => f
                    .storage
                    .append_worker_delivery_deferral(
                        &delivery,
                        ("node", "generation"),
                        DeliveryDeferralReason::WorkerAtCapacity,
                        3,
                        None,
                        confirm,
                    )
                    .await
                    .map(|_| ()),
            }
        };
        tokio::pin!(write);
        tokio::select! {
            biased;
            result = &mut write => panic!("writer was still held: {result:?}"),
            () = tokio::task::yield_now() => {}
        }
        current.store(false, Ordering::Release);
        sqlx::query("ROLLBACK").execute(&mut lock).await.unwrap();
        assert_eq!(
            write.await,
            Err(LedgerError::WorkerDeliveryConnectionExpired)
        );
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    }
}

#[tokio::test]
async fn reassigned_delivery_cannot_admit_input_at_the_original_destination() {
    use azami_formation::{DeliveryId, DeliveryInputBinding, TransitionError};

    let f = Fixture::new().await;
    let assigned = f
        .storage
        .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
            Ok(("generation".into(), true))
        })
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.worker_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    f.storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("generation"), || Ok(()))
        .await
        .unwrap();

    let task = TaskId("assignment".into());
    let mut outgoing = f.worker.clone();
    let mut projection = assigned.projection;
    for (successor, destination) in [
        ("replacement", binding("replacement")),
        ("next", f.worker_binding.clone()),
    ] {
        let command = format!("transfer-{successor}");
        let successor = MemberId(successor.into());
        let transfer = |tasks| SeatingChange::Transfer {
            role: RoleId("worker".into()),
            outgoing: outgoing.clone(),
            successor: successor.clone(),
            binding: destination.clone(),
            tasks,
        };
        let revision = projection.seating_revision(&[transfer(vec![task.clone()])]);
        let entries = [
            f.event(
                &command,
                &command,
                LedgerActor::default(),
                RunTransition::SeatingPlanApplied { entries: 2 },
            ),
            f.event(
                &format!("{command}-seat"),
                &command,
                LedgerActor::default(),
                RunTransition::ChangeSeat(transfer(vec![])),
            ),
            f.event(
                &format!("{command}-handover"),
                &command,
                LedgerActor::default(),
                RunTransition::SeatingHandover {
                    task: task.clone(),
                    successor: successor.clone(),
                    by: None,
                },
            ),
        ];
        projection = f
            .storage
            .append_seating_command(&entries, &f.operator, Some(&revision), |_| true)
            .await
            .unwrap()
            .projection;
        outgoing = successor;
    }
    assert_eq!(projection.seat_binding(&outgoing), Some(&f.worker_binding));

    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let result = f
        .storage
        .append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &f.worker_binding.session_id,
                bind_event_id: "bind",
            },
            (60_000, 10),
            || Ok(()),
        )
        .await;
    assert_eq!(
        result,
        Err(LedgerError::DeliveryTransition(
            TransitionError::InvalidDeliveryDestination
        ))
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
}

#[tokio::test]
async fn input_admission_requires_the_specialized_writer_and_expires_durably() {
    use azami_formation::{
        DeliveryId, DeliveryInputBinding, DeliveryReceiptRecord, DeliveryReceiptSource,
        DeliveryReceiptStage, TransitionError,
    };

    let mut f = Fixture::new().await;
    let task = f.create_task();
    f.storage
        .append_task_fenced_delivery(&task, &f.lead_binding, |_, _| {
            Ok(("generation".into(), true))
        })
        .await
        .unwrap();
    let delivery = DeliveryId("delivery:assign".into());
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.worker_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    f.storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("generation"), || Ok(()))
        .await
        .unwrap();
    let begin = || {
        f.storage.append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &f.worker_binding.session_id,
                bind_event_id: "bind",
            },
            (60_000, 0),
            || Ok(()),
        )
    };
    let mut sqlite = SqliteConnection::connect(&format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display(),
    ))
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE test_permit_parent (id INTEGER PRIMARY KEY);
         CREATE TABLE test_permit_child (
             id INTEGER REFERENCES test_permit_parent(id) DEFERRABLE INITIALLY DEFERRED
         );
         CREATE TRIGGER test_permit_commit_failure
         AFTER INSERT ON azami_ledger_events
         WHEN new.event_type = 'delivery_input_admitted'
         BEGIN
             INSERT INTO test_permit_child (id) VALUES (1);
         END;",
    )
    .execute(&mut sqlite)
    .await
    .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(begin().await, Err(LedgerError::Write));
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    sqlx::query("DROP TRIGGER test_permit_commit_failure")
        .execute(&mut sqlite)
        .await
        .unwrap();
    let event_id = begin().await.unwrap().unwrap();
    let mut attempted_bypass = f
        .storage
        .read_run_events(&f.run)
        .await
        .unwrap()
        .pop()
        .unwrap()
        .entry;
    attempted_bypass.command_id = Some("bypass".into());
    assert_eq!(
        f.storage.append_run_command(&[attempted_bypass]).await,
        Err(LedgerError::InvalidCommand)
    );

    let mut receipt = f.event(
        "wrong-node-receipt",
        "wrong-node-receipt",
        LedgerActor::default(),
        RunTransition::RecordDeliveryReceipt {
            delivery: delivery.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "wrong-node-receipt".into(),
                occurred_at: 1,
                source_at: None,
                stage: DeliveryReceiptStage::Received,
                source: DeliveryReceiptSource::Worker,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: None,
        },
    );
    receipt.node_id = Some("other-node".into());
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_run_command(std::slice::from_ref(&receipt))
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::InvalidReceiptEvidence
        ))
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    assert_eq!(
        f.storage
            .append_run_end(&end, &f.coordinator(), &f.lead_binding)
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved {
                delivery: delivery.clone()
            }
        ))
    );

    let role = RoleId("worker".into());
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let projection = Run::replay(
        &before
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let change = SeatingChange::Vacate {
        role: role.clone(),
        member: f.worker.clone(),
    };
    let revision = projection.seating_revision(std::slice::from_ref(&change));
    let command = "vacate";
    let mut entries = [
        f.event(
            command,
            command,
            LedgerActor::default(),
            RunTransition::SeatingPlanApplied { entries: 1 },
        ),
        f.event(
            "vacate-seat",
            command,
            LedgerActor::default(),
            RunTransition::ChangeSeat(change),
        ),
    ];
    assert!(matches!(
        f.storage.append_seating_command(&entries, &f.operator, Some(&revision), |_| true).await,
        Err(LedgerError::InvalidSeatingPlan(error))
            if error.reason == azami_formation::SeatingError::OpenTasks
    ));
    entries[0].command_id = None;
    assert_eq!(
        f.storage
            .append_seating_command(&entries, &f.operator, Some(&revision), |_| true)
            .await,
        Err(LedgerError::InvalidCommand),
    );
    let after = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(after, before);
    let projection = Run::replay(
        &after
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(projection.occupant(&role), Some(&f.worker));
    assert_eq!(projection.seat_binding(&f.worker), Some(&f.worker_binding));

    let task = TaskId("assignment".into());
    let successor = MemberId("replacement".into());
    let handover = |tasks| SeatingChange::Transfer {
        role: RoleId("worker".into()),
        outgoing: f.worker.clone(),
        successor: successor.clone(),
        binding: binding("replacement"),
        tasks,
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let projection = azami_formation::Run::replay(
        &before
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let revision = projection.seating_revision(&[handover(vec![task.clone()])]);
    let transfer = [
        f.event(
            "transfer",
            "transfer",
            LedgerActor::default(),
            RunTransition::SeatingPlanApplied { entries: 2 },
        ),
        f.event(
            "seat",
            "transfer",
            LedgerActor::default(),
            RunTransition::ChangeSeat(handover(vec![])),
        ),
        f.event(
            "handover",
            "transfer",
            LedgerActor::default(),
            RunTransition::SeatingHandover {
                task: task.clone(),
                successor,
                by: None,
            },
        ),
    ];
    let rejected = f
        .storage
        .append_seating_command(&transfer, &f.operator, Some(&revision), |_| true)
        .await;
    assert!(
        matches!(rejected, Err(LedgerError::InvalidSeatingPlan(error))
        if error.reason == azami_formation::SeatingError::DeliveryInputUnresolved
            && error.task == Some(task.clone()))
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

    let result = f.event(
        "result",
        "result",
        member_actor(&f.worker, "worker", &f.worker_binding),
        RunTransition::RecordReport {
            task: task.clone(),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: f.worker.clone(),
            },
        },
    );
    f.storage
        .append_bound_member_report(&result, &f.worker_binding, "fixture result")
        .await
        .unwrap();
    // The coordinator uses the same bound-member write as Task close.
    let close = f.event(
        "close-without-receipt",
        "close-without-receipt",
        member_actor(&f.lead, "coordinator", &f.lead_binding),
        RunTransition::CloseTask {
            by: f.lead.clone(),
            task: task.clone(),
        },
    );
    assert_eq!(
        f.storage
            .append_bound_member_command(&close, &f.lead_binding)
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved {
                delivery: delivery.clone()
            }
        ))
    );
    let mut legacy_close = f.event(
        "legacy-close",
        "unused",
        member_actor(&f.lead, "coordinator", &f.lead_binding),
        RunTransition::CloseTask {
            by: f.lead.clone(),
            task: task.clone(),
        },
    );
    legacy_close.command_id = None;
    assert_eq!(
        f.storage
            .append_run_command(std::slice::from_ref(&legacy_close))
            .await,
        Err(LedgerError::InvalidCommand)
    );

    let mut legacy_end = f.event(
        "legacy-end",
        "unused",
        LedgerActor::default(),
        RunTransition::End,
    );
    legacy_end.command_id = None;
    assert_eq!(
        f.storage
            .append_run_command(std::slice::from_ref(&legacy_end))
            .await,
        Err(LedgerError::InvalidCommand)
    );

    let admission = f
        .storage
        .read_run_events(&f.run)
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.entry.event_id == event_id)
        .unwrap();
    let occurred_at = admission.entry.occurred_at;
    let RunTransition::AdmitDeliveryInput { admission, .. } = admission.entry.event.transition
    else {
        panic!("an input admission should be saved");
    };
    assert_eq!(admission.abandon_after_ms, occurred_at + 60_001);
    let expiry = async |storage: &Storage| {
        let (_, mut admissions) = storage.scan_delivery_input_expiries(0).await.unwrap();
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].delivery(), &delivery);
        admissions.remove(0)
    };
    let early = expiry(&f.storage).await;
    assert!(matches!(
        f.storage
            .expire_delivery_input(&early, |_, _, _| panic!(
                "the input deadline has not passed"
            ))
            .await,
        Ok(InputExpiryOutcome::Pending)
    ));

    // Restore the admitted Event as if it had been saved before this process
    // started. No test sleep and no bypass through a public ledger write.
    let url = format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display(),
    );
    let mut connection = SqliteConnection::connect(&url).await.unwrap();
    let changed = sqlx::query(
        "UPDATE azami_ledger_events SET occurred_at = 1,
         transition = json_set(transition, '$.delivery_input_admitted.abandon_after_ms', 2)
         WHERE event_id = ?",
    )
    .bind(&event_id)
    .execute(&mut connection)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    drop(connection);
    f.storage = Storage::connect(&url).await.unwrap();
    let expired = expiry(&f.storage).await;
    let held = f
        .storage
        .expire_delivery_input(&expired, |admitted, deadline, now| {
            assert_eq!((admitted, deadline), (1, 2));
            assert!(now > deadline);
            Err(LedgerError::DeliveryTransition(
                TransitionError::DeliveryInputLeaseActive {
                    abandon_after_ms: now + 1,
                },
            ))
        })
        .await;
    assert!(matches!(held, Ok(InputExpiryOutcome::Pending)));
    assert_eq!(
        f.storage
            .append_bound_member_command(&close, &f.lead_binding)
            .await,
        Err(LedgerError::DeliveryTransition(
            TransitionError::DeliveryInputUnresolved {
                delivery: delivery.clone()
            }
        ))
    );
    assert_eq!(
        f.storage.append_run_command(&[legacy_close]).await,
        Err(LedgerError::InvalidCommand)
    );
    let before = f.storage.read_run_events(&f.run).await.unwrap().len();
    for _ in 0..2 {
        assert!(matches!(
            f.storage
                .expire_delivery_input(&expired, |_, _, _| Ok(()))
                .await,
            Ok(InputExpiryOutcome::Finished(None))
        ));
        let recorded = f.storage.read_run_events(&f.run).await.unwrap();
        assert_eq!(recorded.len(), before + 1);
        let recorded: Vec<_> = recorded.into_iter().map(|row| row.entry.event).collect();
        let projection = azami_formation::Run::replay(&recorded).unwrap();
        assert!(!projection.delivery_is_pending(&delivery));
    }
    use azami_formation::{
        DeliveryDeferralReason, DeliveryNativeRoute, DeliveryNonSubmission,
        DeliveryNonSubmissionReason, DeliveryNonSubmissionReport,
    };
    for (permit, expected) in [
        ("wrong", TransitionError::InvalidReceiptEvidence),
        (event_id.as_str(), TransitionError::DeliveryOutcomeRecorded),
    ] {
        let outcome = f
            .storage
            .append_worker_delivery_deferral(
                &delivery,
                ("node", "generation"),
                DeliveryDeferralReason::NoEligibleNativeRoute,
                4,
                Some(DeliveryNonSubmissionReport {
                    admission_event_id: Some(permit),
                    admission_generation: None,
                    details: DeliveryNonSubmission {
                        route: DeliveryNativeRoute::SessionQueue,
                        reason: DeliveryNonSubmissionReason::DeadlineExpired,
                    },
                }),
                || Ok(()),
            )
            .await;
        assert_eq!(outcome, Err(LedgerError::DeliveryTransition(expected)));
    }
    let closed = f
        .storage
        .append_bound_member_command(&close, &f.lead_binding)
        .await
        .unwrap();
    let closed_task = closed.projection.task(&task).unwrap();
    assert!(closed_task.is_closed());
    assert_eq!(closed_task.reports().len(), 1);
    assert_eq!(closed_task.reports()[0].id, ReportId("result".into()));
    assert!(closed.projection.delivery_receipts(&delivery).is_empty());
    assert!(
        closed
            .projection
            .delivery_recovery_proof(&delivery)
            .is_none()
    );
    let ended = f
        .storage
        .append_run_end(&end, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    assert!(!ended.projection.delivery_is_pending(&delivery));
}

#[tokio::test]
async fn seating_intent_replays_only_the_recorded_actor_run_and_selection() {
    for (digest, version, legacy_reader) in [
        (None, 1, false),
        (Some([1; 32]), 3, false),
        (Some([1; 32]), 3, true),
    ] {
        let f = if legacy_reader {
            Fixture::with_reader_support(Some(&[("member_unseated", 1)])).await
        } else {
            Fixture::new().await
        };
        let prior = f.storage.read_run_events(&f.run).await.unwrap();
        let events: Vec<_> = prior.iter().map(|row| row.entry.event.clone()).collect();
        let run = azami_formation::Run::replay(&events).unwrap();
        let vacate = SeatingChange::Vacate {
            role: RoleId("worker".into()),
            member: f.worker.clone(),
        };
        let revision = run.seating_revision(std::slice::from_ref(&vacate));
        let entries = [
            f.event(
                "vacate",
                "vacate",
                LedgerActor::default(),
                RunTransition::SeatingPlanApplied { entries: 1 },
            ),
            f.event(
                "vacate-seat",
                "vacate",
                LedgerActor::default(),
                RunTransition::ChangeSeat(vacate),
            ),
        ];
        let written = f
            .storage
            .append_seating_command_with_intent(
                &entries,
                &f.operator,
                Some(&revision),
                digest,
                |_| true,
            )
            .await;
        if legacy_reader {
            assert_eq!(written, Err(LedgerError::EventKindUnavailable));
            assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), prior);
            continue;
        }
        let written = written.unwrap();
        let stored = f.storage.read_run_events(&f.run).await.unwrap();
        assert_eq!(stored[prior.len()].schema_version, version);
        assert_eq!(stored[prior.len() + 1].schema_version, 1);

        let replay = f
            .storage
            .read_seating_intent(&f.run, "vacate", &f.operator, [1; 32])
            .await;
        assert_eq!(replay, Ok(digest.map(|_| written.projection.clone())));
        assert_eq!(
            f.storage
                .append_seating_command_with_intent(
                    &entries,
                    &f.operator,
                    Some(&[]),
                    Some([1; 32]),
                    |_| unreachable!()
                )
                .await,
            Ok(written.clone()),
        );
        if digest.is_some() {
            for (run, actor, intent) in [
                (RunId("other-run".into()), f.operator.clone(), [1; 32]),
                (
                    f.run.clone(),
                    SeatingActor::Operator {
                        operator_id: "other".into(),
                    },
                    [1; 32],
                ),
                (f.run.clone(), f.operator.clone(), [2; 32]),
            ] {
                assert_eq!(
                    f.storage
                        .read_seating_intent(&run, "vacate", &actor, intent)
                        .await,
                    Err(LedgerError::CommandConflict),
                );
            }
            for changed in [None, Some([2; 32])] {
                assert_eq!(
                    f.storage
                        .append_seating_command_with_intent(
                            &entries,
                            &f.operator,
                            Some(&[]),
                            changed,
                            |_| unreachable!()
                        )
                        .await,
                    Err(LedgerError::CommandConflict),
                );
            }
        }
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), stored);
    }
}

#[tokio::test]
async fn prepared_coordinator_commands_recheck_authority_at_write() {
    stale_coordinator_commands(Fixture::new().await).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_prepared_coordinator_commands_recheck_authority_at_write() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let mut control = PgConnection::connect(&url).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_seated_authority_contract")
        .execute(&mut control)
        .await
        .unwrap();
    let mut isolated = url::Url::parse(&url).unwrap();
    isolated
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_seated_authority_contract");
    let storage = Storage::connect(isolated.as_str()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    stale_coordinator_commands(Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await)
        .await;
    sqlx::query("DROP SCHEMA azami_seated_authority_contract CASCADE")
        .execute(&mut control)
        .await
        .unwrap();
}

async fn stale_coordinator_commands(f: Fixture) {
    let history = f.storage.read_run_events(&f.run).await.unwrap();
    let run = azami_formation::Run::replay(
        &history
            .iter()
            .map(|row| row.entry.event.clone())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let actor = f.coordinator();
    assert!(run.can_manage_seating(&actor));
    let vacate = SeatingChange::Vacate {
        role: RoleId("worker".into()),
        member: f.worker.clone(),
    };
    let revision = run.seating_revision(std::slice::from_ref(&vacate));
    let plan = [
        f.event(
            "prepared-plan",
            "prepared-plan",
            LedgerActor::default(),
            RunTransition::SeatingPlanApplied { entries: 1 },
        ),
        f.event(
            "prepared-vacate",
            "prepared-plan",
            LedgerActor::default(),
            RunTransition::ChangeSeat(vacate),
        ),
    ];
    let end = f.event(
        "prepared-end",
        "prepared-end",
        LedgerActor::default(),
        RunTransition::End,
    );
    let mut follow_on = f.event(
        "prepared-start",
        "prepared-start",
        LedgerActor::default(),
        RunTransition::StartWithSeating {
            name: None,
            start: Box::new(run.start_facts().clone()),
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: Some(f.run.clone()),
            seats: 0,
        },
    );
    follow_on.event.run = RunId("follow-on".into());
    let transfer = SeatingChange::Transfer {
        role: RoleId("coordinator".into()),
        outgoing: f.lead.clone(),
        successor: MemberId("replacement".into()),
        binding: binding("replacement"),
        tasks: vec![],
    };
    let transfer_revision = run.seating_revision(std::slice::from_ref(&transfer));
    let replacement = [
        f.event(
            "replacement",
            "replacement",
            LedgerActor::default(),
            RunTransition::SeatingPlanApplied { entries: 1 },
        ),
        f.event(
            "replacement-seat",
            "replacement",
            LedgerActor::default(),
            RunTransition::ChangeSeat(transfer),
        ),
    ];
    f.storage
        .append_seating_command(&replacement, &f.operator, Some(&transfer_revision), |_| {
            true
        })
        .await
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_seating_command(&plan, &actor, Some(&revision), |_| true)
            .await,
        Err(LedgerError::RunActorRequired)
    );
    assert_eq!(
        f.storage
            .append_run_end(&end, &actor, &f.lead_binding)
            .await,
        Err(LedgerError::SeatBindingChanged)
    );
    assert_eq!(
        f.storage
            .append_seating_command(&[follow_on], &actor, None, |_| true)
            .await,
        Err(LedgerError::RunActorRequired)
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    assert!(
        f.storage
            .read_run_events(&RunId("follow-on".into()))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn task_prefix_retry_recovers_legacy_identity_only_for_matching_authorized_intent() {
    let f = Fixture::new().await;
    let mut legacy = f.create_task();
    if let RunTransition::IssueTask { task, .. } = &mut legacy.event.transition {
        task.id = TaskId("assignment:assign".into());
    }
    let original = f
        .storage
        .append_task_fenced_delivery(&legacy, &f.lead_binding, |_, _| {
            Err(azami_formation::DeliveryDeferralReason::WorkerUnavailable)
        })
        .await
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let mut current = legacy.clone();
    if let RunTransition::IssueTask { task, .. } = &mut current.event.transition {
        task.id = TaskId("task:assign".into());
    }
    for _ in 0..2 {
        let recovered = f
            .storage
            .append_task_fenced_delivery(&current, &f.lead_binding, |_, _| {
                panic!("a deferred creation retry must not submit new input")
            })
            .await
            .unwrap();
        assert_eq!(recovered, original);
    }
    let mut conflict = current.clone();
    if let RunTransition::IssueTask { task, .. } = &mut conflict.event.transition {
        task.summary.push_str(" changed");
    }
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&conflict, &f.lead_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::CommandConflict)
    );
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&current, &f.worker_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::CommandConflict)
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let mut other_actor = current.clone();
    other_actor.actor = member_actor(&f.worker, "worker", &f.worker_binding);
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&other_actor, &f.worker_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::CommandConflict)
    );
    let mut other_session = current.clone();
    other_session.actor.session_id = Some("another-session".into());
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&other_session, &f.lead_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::CommandConflict)
    );
    let mut fresh = current.clone();
    fresh.command_id = Some("fresh".into());
    fresh.event_id = "fresh".into();
    if let RunTransition::IssueTask { task, .. } = &mut fresh.event.transition {
        task.id = TaskId("task:fresh".into());
    }
    let (one, two) = tokio::join!(
        f.storage
            .append_task_fenced_delivery(&fresh, &f.lead_binding, |_, _| Err(
                azami_formation::DeliveryDeferralReason::WorkerUnavailable
            )),
        f.storage
            .append_task_fenced_delivery(&fresh, &f.lead_binding, |_, _| Err(
                azami_formation::DeliveryDeferralReason::WorkerUnavailable
            ))
    );
    assert_eq!(one.unwrap(), two.unwrap());
    let mut rollback = fresh.clone();
    if let RunTransition::IssueTask { task, .. } = &mut rollback.event.transition {
        task.id = TaskId("assignment:fresh".into());
    }
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&rollback, &f.lead_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::CommandConflict)
    );
    for (command, id) in [
        ("cancel-legacy", "assignment:assign"),
        ("cancel-fresh", "task:fresh"),
    ] {
        let cancel = f.event(
            command,
            command,
            LedgerActor::default(),
            RunTransition::CancelTask {
                task: TaskId(id.into()),
                reason: "Complete the replay fixture".into(),
            },
        );
        f.storage
            .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
            .await
            .unwrap();
    }
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    f.storage
        .append_run_end(&end, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    let ended = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&current, &f.lead_binding, |_, _| unreachable!())
            .await
            .unwrap(),
        original
    );
    for (request, binding) in [
        (&conflict, &f.lead_binding),
        (&other_actor, &f.worker_binding),
        (&other_session, &f.lead_binding),
    ] {
        assert_eq!(
            f.storage
                .append_task_fenced_delivery(request, binding, |_, _| unreachable!())
                .await,
            Err(LedgerError::CommandConflict)
        );
    }
    let mut new_after_end = current.clone();
    new_after_end.command_id = Some("after-end".into());
    new_after_end.event_id = "after-end".into();
    if let RunTransition::IssueTask { task, .. } = &mut new_after_end.event.transition {
        task.id = TaskId("task:after-end".into());
    }
    assert_eq!(
        f.storage
            .append_task_fenced_delivery(&new_after_end, &f.lead_binding, |_, _| unreachable!())
            .await,
        Err(LedgerError::RunEnded)
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), ended);
}

#[tokio::test]
async fn ends_after_replaying_a_v1_cancellation_for_a_window_seat() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ledger.sqlite");
    let url = format!("sqlite://{}?mode=rwc", path.display());
    let storage = Storage::open_ledger(&url, MigrationMode::Explicit)
        .await
        .unwrap();
    let destination = SeatBinding {
        window_id: Some("worker-window".into()),
        ..binding("worker")
    };
    let fixture =
        Fixture::with_worker_binding(directory, storage, RunId("run".into()), destination.clone())
            .await;
    fixture
        .storage
        .append_bound_member_command(&fixture.create_task(), &fixture.lead_binding)
        .await
        .unwrap();
    let cancel = fixture.event(
        "cancel",
        "cancel",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("assignment".into()),
            reason: "Withdraw fixture work".into(),
        },
    );
    fixture
        .storage
        .append_task_cancellation(&cancel, &fixture.coordinator(), &fixture.lead_binding)
        .await
        .unwrap();
    let events = fixture.storage.read_run_events(&fixture.run).await.unwrap();
    let notice = events.last().unwrap();
    assert_eq!(notice.schema_version, 1);
    let RunTransition::RegisterCancellationNotice {
        delivery,
        destination: recorded,
        ..
    } = &notice.entry.event.transition
    else {
        panic!("the Task cancellation must persist a cancellation notice");
    };
    assert_eq!(
        *recorded,
        Some(SeatBinding {
            window_id: None,
            ..destination.clone()
        })
    );

    // Use a new storage instance to force replay from the existing v1 row.
    let reopened = Storage::connect(&url).await.unwrap();
    let end = fixture.event("end", "end", LedgerActor::default(), RunTransition::End);
    let ended = reopened
        .append_run_end(&end, &fixture.coordinator(), &fixture.lead_binding)
        .await
        .unwrap();
    assert!(ended.projection.is_ended());
    assert_eq!(
        ended.projection.delivery_destination(delivery),
        Some(&destination)
    );
}

#[tokio::test]
async fn cancellation_notice_survives_both_dispatch_crash_boundaries_once() {
    let f = Fixture::new().await;
    cancellation_notice_dispatch(&f, &f.sqlite_url(), None).await;
    for operation in ["leave", "move", "transfer-coordinator"] {
        for admit_first in [false, true] {
            let f = Fixture::new().await;
            cancellation_notice_dispatch(&f, &f.sqlite_url(), Some((operation, admit_first))).await;
        }
    }
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL database"]
async fn postgres_cancellation_notice_and_seating_commit_in_either_order() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let storage = Storage::open_ledger(database.url(), MigrationMode::Explicit)
        .await
        .unwrap();
    let mut reader = PgConnection::connect(database.url()).await.unwrap();
    sqlx::query(
        "INSERT INTO azami_ledger_readers (id, expires_at, readable_events)
         VALUES ('old-reader', 9223372036854775807, $1::jsonb)",
    )
    .bind(
        serde_json::to_string(&[LEGACY_READER_EVENTS, &[("assignment_canceled", 1)]].concat())
            .unwrap(),
    )
    .execute(&mut reader)
    .await
    .unwrap();
    let fixture = Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await;
    assert_cancellation_reader_rollback(&fixture).await;
    sqlx::query("DELETE FROM azami_ledger_readers WHERE id = 'old-reader'")
        .execute(&mut reader)
        .await
        .unwrap();

    for operation in ["leave", "move", "transfer-coordinator"] {
        for admit_first in [false, true] {
            let database = azami_storage::PostgresDatabase::create().await.unwrap();
            let storage = Storage::open_ledger(database.url(), MigrationMode::Explicit)
                .await
                .unwrap();
            let f = Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await;
            cancellation_notice_dispatch(&f, database.url(), Some((operation, admit_first))).await;
        }
    }
}

async fn cancellation_notice_dispatch(f: &Fixture, url: &str, seating: Option<(&str, bool)>) {
    use azami_formation::DeliveryInputBinding;
    let mut issue = f.create_task();
    let (destination, unrelated, unchanged) =
        if matches!(seating, Some(("transfer-coordinator", _))) {
            let RunTransition::IssueTask { task, .. } = &mut issue.event.transition else {
                unreachable!()
            };
            task.member = f.lead.clone();
            (&f.lead_binding, &f.worker, &f.worker_binding)
        } else {
            (&f.worker_binding, &f.lead, &f.lead_binding)
        };
    let issued = f
        .storage
        .append_bound_member_command(&issue, &f.lead_binding)
        .await
        .unwrap();
    let cancel = f.event(
        "cancel-notice",
        "cancel-notice",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("assignment".into()),
            reason: "Withdraw fixture work".into(),
        },
    );
    let assignee = if destination == &f.lead_binding {
        &f.lead
    } else {
        &f.worker
    };
    let role = if assignee == &f.lead {
        "coordinator"
    } else {
        "worker"
    };
    let report = f.event(
        "cancel-order-result",
        "cancel-order-result",
        member_actor(assignee, role, destination),
        RunTransition::RecordReport {
            task: TaskId("assignment".into()),
            report: Report {
                id: ReportId("cancel-order-result".into()),
                kind: ReportKind::Result,
                by: assignee.clone(),
            },
        },
    );
    let submit_result = || {
        f.storage.append_bound_member_report(
            &report,
            destination,
            "Result at the cancellation boundary",
        )
    };
    let result_first = seating.is_some_and(|(operation, admit)| operation == "move" && admit);
    if result_first {
        submit_result().await.unwrap();
    }
    let first = f
        .storage
        .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
        .await
        .unwrap();
    assert_eq!(first.sequences.len(), 2);
    assert_eq!(
        f.storage
            .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
            .await
            .unwrap(),
        first
    );
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(
                e.entry.event.transition,
                RunTransition::RegisterCancellationNotice { .. }
            ))
            .count(),
        1
    );
    if !result_first {
        assert!(
            submit_result().await.is_err(),
            "canceled Task recorded a Result"
        );
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), events);
    } else {
        assert_eq!(
            events
                .iter()
                .filter(|event| {
                    event.entry.command_id.as_deref() == Some("cancel-order-result")
                        && matches!(
                            event.entry.event.transition,
                            RunTransition::RecordReport { .. }
                        )
                })
                .count(),
            1
        );
    }
    let origin = "https://fixture.invalid";
    seed_worker(url, origin, &[2; 32]).await;
    // Discard all in-memory scheduling state at boundary 1. Reopen the same
    // ledger as a replacement server would, without repeating cancellation.
    let replacement = Storage::connect(url).await.unwrap();
    let _reader = replacement.register_ledger_reader().await.unwrap();
    let (_, candidates) = replacement
        .cancellation_offer_candidates("node", "g1", 0, &mut std::collections::HashSet::new())
        .await
        .unwrap();
    assert_eq!(candidates.len(), 1);
    let notice = &candidates[0];
    assert_eq!(
        notice.delivery,
        DeliveryId("delivery:cancel:cancel-notice".into())
    );
    let (left, right) = tokio::join!(
        replacement.reserve_cancellation_offer(notice, "g1", (origin, &[2; 32]), true, || Ok(())),
        replacement.reserve_cancellation_offer(notice, "g1", (origin, &[2; 32]), true, || Ok(()))
    );
    assert_ne!(left.unwrap(), right.unwrap());
    // Boundary 2: reservation persisted, no stream write/admission happened.
    drop(replacement);
    let restarted = Storage::connect(url).await.unwrap();
    let _reader = restarted.register_ledger_reader().await.unwrap();
    let (_, candidates) = restarted
        .cancellation_offer_candidates("node", "g2", 0, &mut std::collections::HashSet::new())
        .await
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert!(
        restarted
            .reserve_cancellation_offer(&candidates[0], "g2", (origin, &[2; 32]), true, || Ok(()))
            .await
            .unwrap()
    );
    let events = restarted.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(
                e.entry.event.transition,
                RunTransition::ReserveFencedDeliveryOffer {
                    previous_generation: None,
                    ..
                }
            ))
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(
                e.entry.event.transition,
                RunTransition::ReserveFencedDeliveryOffer {
                    previous_generation: Some(_),
                    ..
                }
            ))
            .count(),
        1
    );
    assert!(
        restarted
            .cancellation_offer_candidates("node", "g2", 0, &mut std::collections::HashSet::new())
            .await
            .unwrap()
            .1
            .is_empty()
    );

    // A cancellation notice remains live even though its Task is closed.
    let delivery = DeliveryId("delivery:cancel:cancel-notice".into());
    let mut bind = f.event(
        "bind-notice",
        "bind-notice",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: delivery.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: destination.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    restarted
        .append_worker_delivery_evidence_for_offer(&bind, Some("g2"), || Ok(()))
        .await
        .unwrap();
    let admit = async |generation, session| {
        restarted
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation,
                    expected_session_id: session,
                    bind_event_id: "bind-notice",
                },
                (60_000, 0),
                || Ok(()),
            )
            .await
    };
    let session = destination.session_id.as_str();
    for (generation, session) in [("g1", session), ("g2", "other-conversation")] {
        assert!(admit(generation, session).await.is_err());
    }
    if let Some((operation, admit_first)) = seating {
        let change = match operation {
            "leave" => SeatingChange::Vacate {
                role: RoleId("worker".into()),
                member: f.worker.clone(),
            },
            "move" => SeatingChange::Reseat {
                source: RoleId("worker".into()),
                destination: RoleId("former".into()),
                member: f.worker.clone(),
                binding: destination.clone(),
            },
            _ => SeatingChange::Transfer {
                role: RoleId("coordinator".into()),
                outgoing: f.lead.clone(),
                successor: MemberId("next".into()),
                binding: binding("next"),
                tasks: vec![],
            },
        };
        let seat = |id, transition| f.event(id, "change", LedgerActor::default(), transition);
        let revision = first
            .projection
            .seating_revision(std::slice::from_ref(&change));
        let prior_revision = issued
            .projection
            .seating_revision(std::slice::from_ref(&change));
        let plan = [
            seat("plan", RunTransition::SeatingPlanApplied { entries: 1 }),
            seat("seat", RunTransition::ChangeSeat(change)),
        ];
        let seat =
            || restarted.append_seating_command(&plan, &f.operator, Some(&revision), |_| true);
        if admit_first {
            let _ = admit("g2", session).await.unwrap();
            let before = restarted.read_run_events(&f.run).await.unwrap();
            assert_eq!(
                restarted
                    .append_seating_command(&plan, &f.operator, Some(&prior_revision), |_| true)
                    .await,
                Err(LedgerError::SeatingPlanStale {
                    current_revision: revision.clone()
                }),
            );
            assert_eq!(restarted.read_run_events(&f.run).await.unwrap(), before);
            let error = seat().await.unwrap_err();
            assert_eq!(error.code(), "delivery_input_unresolved");
            assert_eq!(restarted.read_run_events(&f.run).await.unwrap(), before);
        } else {
            let seated = seat().await.unwrap();
            assert_eq!(seated.projection.seat_binding(unrelated), Some(unchanged));
        }
        assert!(admit("g2", session).await.is_err());
        assert!(
            restarted
                .cancellation_offer_candidates("node", "g3", 0, &mut Default::default())
                .await
                .unwrap()
                .1
                .is_empty()
        );
        return;
    }
    assert!(admit("g2", session).await.unwrap().is_some());
    assert!(
        !restarted
            .delivery_retirement_ready("node", "g2", || unreachable!())
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn cancellation_notice_reader_gate_rolls_back_the_whole_command() {
    let f = Fixture::with_reader_support(Some(&[("assignment_canceled", 1)])).await;
    assert_cancellation_reader_rollback(&f).await;
}

async fn assert_cancellation_reader_rollback(f: &Fixture) {
    f.storage
        .append_bound_member_command(&f.create_task(), &f.lead_binding)
        .await
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let cancel = f.event(
        "cancel",
        "cancel",
        LedgerActor::default(),
        RunTransition::CancelTask {
            task: TaskId("assignment".into()),
            reason: "withdraw".into(),
        },
    );
    assert_eq!(
        f.storage
            .append_task_cancellation(&cancel, &f.coordinator(), &f.lead_binding)
            .await,
        Err(LedgerError::EventKindUnavailable)
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
}

#[tokio::test]
async fn an_expired_notice_keeps_its_base_reason_for_an_older_reader() {
    use azami_formation::{
        DeliveryDeferralReason, DeliveryNativeRoute, DeliveryNonSubmission,
        DeliveryNonSubmissionReason as Reason, DeliveryNonSubmissionReport,
    };

    let f = Fixture::with_reader_support(Some(&[
        ("delivery_capacity_deferred", 1),
        ("delivery_input_not_sent", 1),
    ]))
    .await;
    f.storage
        .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
            Ok(("generation".into(), false))
        })
        .await
        .unwrap();
    f.storage
        .append_worker_delivery_deferral(
            &DeliveryId("delivery:assign".into()),
            (f.worker_binding.node_id.as_str(), "generation"),
            DeliveryDeferralReason::NoEligibleNativeRoute,
            4,
            Some(DeliveryNonSubmissionReport {
                admission_event_id: None,
                admission_generation: None,
                details: DeliveryNonSubmission {
                    route: DeliveryNativeRoute::SessionSocket,
                    reason: Reason::NoticeExpired,
                },
            }),
            || Ok(()),
        )
        .await
        .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    let last = events.last().unwrap();
    assert_eq!(last.schema_version, 1);
    assert!(matches!(
        &last.entry.event.transition,
        RunTransition::ConfirmDeliveryNoInput { details, .. }
            if details.reason == Reason::DeadlineExpired
    ));
}

#[tokio::test]
async fn a_route_deadline_is_recorded_before_admission() {
    use azami_formation::{
        DeliveryDeferralReason, DeliveryNativeRoute, DeliveryNonSubmission,
        DeliveryNonSubmissionReason, DeliveryNonSubmissionReport, DeliveryRecoveryProof,
    };

    for old_reader in [false, true] {
        let f = Fixture::with_reader_support(
            old_reader.then_some(&[("delivery_capacity_deferred", 1)][..]),
        )
        .await;
        // The old reader case starts with a historical reservation, not a
        // downgrade of a current fenced offer.
        f.storage
            .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
                Ok(("generation".into(), !old_reader))
            })
            .await
            .unwrap();
        let delivery = DeliveryId("delivery:assign".into());
        let worker = (f.worker_binding.node_id.as_str(), "generation");
        let details = DeliveryNonSubmission {
            route: DeliveryNativeRoute::SessionQueue,
            reason: DeliveryNonSubmissionReason::DeadlineExpired,
        };
        let record_deadline = || {
            f.storage.append_worker_delivery_deferral(
                &delivery,
                worker,
                DeliveryDeferralReason::NoEligibleNativeRoute,
                4,
                Some(DeliveryNonSubmissionReport {
                    admission_event_id: None,
                    admission_generation: None,
                    details,
                }),
                || Ok(()),
            )
        };
        let before = f.storage.read_run_events(&f.run).await.unwrap();
        if old_reader {
            assert_eq!(
                record_deadline().await,
                Err(LedgerError::EventKindUnavailable)
            );
            assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

            let path = f._directory.path().join("ledger.sqlite");
            let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
                .await
                .unwrap();
            sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
                .execute(&mut connection)
                .await
                .unwrap();
            f.storage.register_ledger_reader().await.unwrap();
        }
        let recorded = record_deadline().await.unwrap().unwrap();
        let events = f.storage.read_run_events(&f.run).await.unwrap();
        assert_eq!(events.len(), before.len() + 1);
        let last = events.last().unwrap();
        assert_eq!(last.entry.event_id, recorded);
        assert!(matches!(
            &last.entry.event.transition,
            RunTransition::ConfirmDeliveryNoInput {
                delivery: id,
                admission_event_id: None,
                details: persisted,
                ..
            } if id == &delivery && *persisted == details
        ));
        let projection = azami_formation::Run::replay(
            &events
                .into_iter()
                .map(|event| event.entry.event)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            projection.delivery_recovery_proof(&delivery),
            Some(DeliveryRecoveryProof::BeforeAdmission)
        );
        assert!(projection.delivery_recovery_target(&delivery).is_some());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LateReport {
    Moved,
    MovedTwice,
    Returned,
    Started,
    SessionMismatch,
    ManualSeat,
}

const LATE_REPORTS: [LateReport; 6] = [
    LateReport::Moved,
    LateReport::MovedTwice,
    LateReport::Returned,
    LateReport::Started,
    LateReport::SessionMismatch,
    LateReport::ManualSeat,
];

#[tokio::test]
async fn sqlite_an_unsent_report_after_a_seat_move_continues_the_task() {
    for case in LATE_REPORTS {
        late_unsent_report(Fixture::new().await, case).await;
    }
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_an_unsent_report_after_a_seat_move_continues_the_task() {
    for case in LATE_REPORTS {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        let storage = Storage::connect(database.url()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        late_unsent_report(
            Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await,
            case,
        )
        .await;
    }
}

async fn move_lead(f: &Fixture, command: &str, session: &str) -> Vec<DeliveryId> {
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, previous) = f
        .storage
        .read_rebind_placement(&f.run, &authority, &f.lead)
        .await
        .unwrap();
    let destination = SeatBinding {
        session_id: session.into(),
        ..f.lead_binding.clone()
    };
    f.storage
        .rebind_member(
            azami_storage::MemberRebind {
                run: &f.run,
                member: &f.lead,
                previous_placement: &previous,
                destination: &destination,
                binding_revision: command,
                command_id: command,
                occurred_at: 5,
            },
            authority,
            |_| async { Ok(((), Ok(()))) },
        )
        .await
        .unwrap()
        .continued
        .into_iter()
        .map(|(_, delivery)| delivery)
        .collect()
}

/// An admitted input whose seat moves before the Worker reports it unsent.
async fn late_unsent_report(f: Fixture, case: LateReport) {
    use azami_formation::{
        DeliveryDeferralReason, DeliveryInputBinding, DeliveryNativeRoute, DeliveryNonSubmission,
        DeliveryNonSubmissionReason, DeliveryNonSubmissionReport, DeliveryReceiptRecord,
        DeliveryReceiptSource, DeliveryReceiptStage,
    };

    let origin = "http://127.0.0.1:7413";
    azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, "node", origin, &[32; 32])
        .await
        .unwrap();
    // The owner can move only the coordinator's seat, so it holds the Task.
    let mut assign = f.create_task();
    let RunTransition::IssueTask { task, .. } = &mut assign.event.transition else {
        unreachable!("the fixture issues a Task");
    };
    task.member = f.lead.clone();
    f.storage
        .append_task_fenced_delivery(&assign, &f.lead_binding, |_, _| {
            Ok(("generation".into(), true))
        })
        .await
        .unwrap();
    let original = DeliveryId("delivery:assign".into());
    let mut bind = f.event(
        "bind",
        "bind",
        LedgerActor::default(),
        RunTransition::BindDeliverySession {
            delivery: original.clone(),
            evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                session_id: f.lead_binding.session_id.clone(),
                token_digest: [7; 32],
                native_session_id: Some("native-session".into()),
            },
        },
    );
    bind.node_id = Some("node".into());
    f.storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("generation"), || Ok(()))
        .await
        .unwrap();
    let admission = f
        .storage
        .append_delivery_input_admission(
            &original,
            "node",
            DeliveryInputBinding {
                generation: "generation",
                expected_session_id: &f.lead_binding.session_id,
                bind_event_id: "bind",
            },
            (60_000, 0),
            || Ok(()),
        )
        .await
        .unwrap()
        .unwrap();

    assert!(move_lead(&f, "move-1", "second").await.is_empty());
    let current = match case {
        LateReport::MovedTwice => "third",
        LateReport::Returned => f.lead_binding.session_id.as_str(),
        _ => "second",
    };
    if current != "second" {
        assert!(move_lead(&f, "move-2", current).await.is_empty());
    }
    // An open Task cannot be withdrawn while its input is unresolved.
    if case == LateReport::Moved {
        let cancel = f.event(
            "cancel",
            "cancel",
            LedgerActor::default(),
            RunTransition::CancelTask {
                task: TaskId("assignment".into()),
                reason: "Work is no longer needed".into(),
            },
        );
        let seat = SeatBinding {
            session_id: current.into(),
            ..f.lead_binding.clone()
        };
        assert!(matches!(
            f.storage
                .append_task_cancellation(&cancel, &f.coordinator_at(&seat), &seat)
                .await,
            Err(LedgerError::DeliveryTransition(
                azami_formation::TransitionError::DeliveryInputUnresolved { .. }
            ))
        ));
    }
    if case == LateReport::Started {
        let mut started = f.event(
            "started",
            "started",
            LedgerActor::default(),
            RunTransition::RecordDeliveryReceipt {
                delivery: original.clone(),
                receipt: DeliveryReceiptRecord {
                    event_id: "started".into(),
                    occurred_at: 1,
                    source_at: None,
                    stage: DeliveryReceiptStage::TurnStarted,
                    source: DeliveryReceiptSource::AgentHook,
                    after_run_end: false,
                },
                owned_evidence: None,
                hook_evidence: Some(azami_formation::DeliveryHookEvidence {
                    session_id: "native-session".into(),
                    token_digest: [7; 32],
                }),
            },
        );
        started.node_id = Some("node".into());
        f.storage
            .append_worker_delivery_evidence(&started, || Ok(()))
            .await
            .unwrap();
    }

    let manual = |seat: &SeatBinding, relocated: bool| {
        assert_eq!((seat.session_id.as_str(), relocated), (current, false));
        azami_storage::RebindDelivery::OwnedManual
    };
    let report = || {
        f.storage.append_worker_deferral_with_credential(
            &original,
            ("node", "generation"),
            DeliveryDeferralReason::NoEligibleNativeRoute,
            9,
            (
                Some(DeliveryNonSubmissionReport {
                    admission_event_id: Some(&admission),
                    admission_generation: None,
                    details: DeliveryNonSubmission {
                        route: DeliveryNativeRoute::SessionQueue,
                        reason: if case == LateReport::SessionMismatch {
                            DeliveryNonSubmissionReason::SessionMismatch
                        } else {
                            DeliveryNonSubmissionReason::DeadlineExpired
                        },
                    },
                }),
                None,
                None,
                (case == LateReport::ManualSeat).then_some(&manual),
            ),
            || Ok(()),
        )
    };
    let first = report().await;
    assert_eq!(first.is_ok(), case != LateReport::Started, "{case:?}");
    // A repeated report never adds another attempt.
    assert_eq!(report().await, first, "{case:?}");

    let rebounds = async || {
        f.storage
            .read_run_events(&f.run)
            .await
            .unwrap()
            .into_iter()
            .filter_map(|row| match row.entry.event.transition {
                RunTransition::RegisterReboundDelivery {
                    delivery,
                    predecessor,
                    destination,
                    before_admission,
                } => Some((
                    delivery,
                    predecessor,
                    destination.session_id,
                    before_admission,
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let recorded = rebounds().await;
    if matches!(
        case,
        LateReport::Started | LateReport::SessionMismatch | LateReport::ManualSeat
    ) {
        assert_eq!(recorded, [], "{case:?}");
        return;
    }
    let [(rebound, predecessor, session, before_admission)] = recorded.as_slice() else {
        panic!("{case:?}: the Task needs one attempt at its current seat, found {recorded:?}");
    };
    assert_eq!(
        (predecessor, session.as_str(), *before_admission),
        (&original, current, false),
        "{case:?}"
    );
    // The Server wakes the current seat through the original Delivery's report.
    let (_, destination) = f
        .storage
        .delivery_recovery_wake_target(&original)
        .await
        .unwrap()
        .expect("the current seat can be checked at once");
    assert_eq!(destination.session_id, current, "{case:?}");

    // One more move extends the same chain.
    let next = move_lead(&f, "move-last", "last").await;
    let recorded = rebounds().await;
    assert_eq!(recorded.len(), 2, "{case:?}");
    assert_eq!(next, [recorded[1].0.clone()], "{case:?}");
    assert_eq!(&recorded[1].1, rebound, "{case:?}");
    let (_, candidates) = f
        .storage
        .deferred_delivery_candidates(
            "node",
            "next-generation",
            None,
            0,
            &mut std::collections::HashSet::new(),
        )
        .await
        .unwrap();
    let [candidate] = candidates.as_slice() else {
        panic!("{case:?}: expected one attempt, found {}", candidates.len());
    };
    let (offered, _) = f
        .storage
        .recover_deferred_delivery(
            candidate,
            azami_formation::DeliveryRecoveryOutcome::Ready,
            "next-generation",
            (origin, &[32; 32]),
            None,
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(offered.as_ref(), Some(&next[0]), "{case:?}");
}

#[tokio::test]
async fn worker_retirement_rejects_unfenced_reservations_even_after_event_activation() {
    let f = Fixture::with_reader_support(Some(&[("delivery_capacity_deferred", 1)])).await;
    let node = &f.worker_binding.node_id;
    // Seed a historical reservation recorded before fenced offers were active.
    let first = f
        .storage
        .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
            Ok(("retiring".into(), false))
        })
        .await
        .unwrap();
    assert!(
        first
            .projection
            .delivery_is_pending(&DeliveryId("delivery:assign".into()))
    );
    assert_eq!(
        f.storage
            .delivery_retirement_ready(node, "retiring", || Ok(()))
            .await,
        Err(LedgerError::EventKindUnavailable)
    );

    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display()
    ))
    .await
    .unwrap();
    sqlx::query("UPDATE azami_ledger_readers SET expires_at = 0 WHERE id = 'old-reader'")
        .execute(&mut connection)
        .await
        .unwrap();
    let _reader = f.storage.register_ledger_reader().await.unwrap();

    assert!(
        !f.storage
            .delivery_retirement_ready(node, "retiring", || Ok(()))
            .await
            .unwrap()
    );
    let mut next = f.create_task();
    next.command_id = Some("next".into());
    next.event_id = "next".into();
    if let RunTransition::IssueTask { task, .. } = &mut next.event.transition {
        task.id = TaskId("task:next".into());
    }
    let second = f
        .storage
        .append_task_fenced_delivery(&next, &f.lead_binding, |_, _| Ok(("fenced".into(), true)))
        .await
        .unwrap();
    assert!(
        second
            .projection
            .delivery_is_pending(&DeliveryId("delivery:next".into()))
    );
    assert!(
        f.storage
            .delivery_retirement_ready(node, "fenced", || Ok(()))
            .await
            .unwrap()
    );
    assert_eq!(
        f.storage
            .delivery_retirement_ready(node, "fenced", || Err(
                LedgerError::WorkerDeliveryConnectionExpired
            ))
            .await,
        Err(LedgerError::WorkerDeliveryConnectionExpired)
    );
    assert!(
        !f.storage
            .delivery_retirement_ready(node, "retiring", || Ok(()))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn worker_retirement_ignores_closed_task_reservations() {
    verify_closed_task_retirement(Fixture::new().await, false).await;
}

#[tokio::test]
async fn worker_retirement_ignores_closed_task_fenced_reservations() {
    verify_closed_task_retirement(Fixture::new().await, true).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_worker_retirement_ignores_closed_task_reservations() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let mut control = PgConnection::connect(&url).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_closed_task_retirement")
        .execute(&mut control)
        .await
        .unwrap();
    let mut isolated = url::Url::parse(&url).unwrap();
    isolated
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_closed_task_retirement");
    let storage = Storage::connect(isolated.as_str()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    verify_closed_task_retirement(
        Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await,
        false,
    )
    .await;
    sqlx::query("DROP SCHEMA azami_closed_task_retirement CASCADE")
        .execute(&mut control)
        .await
        .unwrap();
}

async fn verify_closed_task_retirement(f: Fixture, fenced: bool) {
    let node = &f.worker_binding.node_id;
    let delivery = DeliveryId("delivery:assign".into());
    let task = TaskId("assignment".into());
    let assigned = f
        .storage
        .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
            Ok(("retiring".into(), fenced))
        })
        .await
        .unwrap();
    assert!(assigned.projection.delivery_is_pending(&delivery));
    assert_eq!(
        assigned.projection.fenced_delivery_generation(&delivery),
        fenced.then_some("retiring")
    );
    assert_eq!(
        f.storage
            .delivery_retirement_ready(node, "retiring", || Ok(()))
            .await
            .unwrap(),
        fenced
    );

    let report = f.event(
        "result",
        "result",
        member_actor(&f.worker, "worker", &f.worker_binding),
        RunTransition::RecordReport {
            task: task.clone(),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: f.worker.clone(),
            },
        },
    );
    f.storage
        .append_bound_member_report(&report, &f.worker_binding, "Finished")
        .await
        .unwrap();
    let close = f.event(
        "close",
        "close",
        member_actor(&f.lead, "coordinator", &f.lead_binding),
        RunTransition::CloseTask {
            by: f.lead.clone(),
            task: task.clone(),
        },
    );
    let closed = f
        .storage
        .append_bound_member_command(&close, &f.lead_binding)
        .await
        .unwrap();
    assert!(closed.projection.task(&task).unwrap().is_closed());
    assert!(closed.projection.delivery_is_pending(&delivery));
    assert!(
        closed
            .projection
            .delivery_reoffer_target(&delivery)
            .is_none()
    );
    let before = f.storage.read_run_events(&f.run).await.unwrap();

    let mut sealed = false;
    assert!(
        f.storage
            .delivery_retirement_ready(node, "retiring", || {
                sealed = true;
                Ok(())
            })
            .await
            .unwrap()
    );
    assert!(sealed);
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReceiptlessClose {
    Expired,
    NoResult,
    Active,
    Reassigned,
}

const RECEIPTLESS_CASES: [ReceiptlessClose; 4] = [
    ReceiptlessClose::Expired,
    ReceiptlessClose::NoResult,
    ReceiptlessClose::Active,
    ReceiptlessClose::Reassigned,
];

#[tokio::test]
async fn close_after_result_preserves_delivery_evidence() {
    for case in RECEIPTLESS_CASES {
        check_receiptless_close(Fixture::new().await, case).await;
    }
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_close_after_result_preserves_delivery_evidence() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let mut control = PgConnection::connect(&url).await.unwrap();
    for case in RECEIPTLESS_CASES {
        sqlx::query("CREATE SCHEMA azami_close_after_result")
            .execute(&mut control)
            .await
            .unwrap();
        let mut isolated = url::Url::parse(&url).unwrap();
        isolated
            .query_pairs_mut()
            .append_pair("options", "-csearch_path=azami_close_after_result");
        let storage = Storage::connect(isolated.as_str()).await.unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        check_receiptless_close(
            Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await,
            case,
        )
        .await;
        sqlx::query("DROP SCHEMA azami_close_after_result CASCADE")
            .execute(&mut control)
            .await
            .unwrap();
    }
}

async fn check_receiptless_close(f: Fixture, case: ReceiptlessClose) {
    use azami_formation::{DeliveryId, DeliveryInputBinding, TransitionError};

    let task = TaskId("assignment".into());
    let delivery = DeliveryId("delivery:assign".into());
    let assigned = f
        .storage
        .append_task_fenced_delivery(&f.create_task(), &f.lead_binding, |_, _| {
            Ok(("generation".into(), true))
        })
        .await
        .unwrap();
    if case != ReceiptlessClose::NoResult {
        let mut report = f.event(
            "result",
            "result",
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                task: task.clone(),
                report: Report {
                    id: ReportId("result".into()),
                    by: f.worker.clone(),
                    kind: ReportKind::Result,
                },
            },
        );
        report.occurred_at = std::time::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_millis()
            .try_into()
            .unwrap();
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "Observed Result")
            .await
            .unwrap();
    }
    if case == ReceiptlessClose::Reassigned {
        let successor = MemberId("replacement".into());
        let transfer = |tasks| SeatingChange::Transfer {
            role: RoleId("worker".into()),
            outgoing: f.worker.clone(),
            successor: successor.clone(),
            binding: binding("replacement"),
            tasks,
        };
        let revision = assigned
            .projection
            .seating_revision(&[transfer(vec![task.clone()])]);
        let seating = [
            RunTransition::SeatingPlanApplied { entries: 2 },
            RunTransition::ChangeSeat(transfer(vec![])),
            RunTransition::SeatingHandover {
                task: task.clone(),
                successor: successor.clone(),
                by: None,
            },
        ];
        let entries = seating
            .into_iter()
            .enumerate()
            .map(|(index, transition)| {
                f.event(
                    &format!("transfer-{index}"),
                    "transfer",
                    LedgerActor::default(),
                    transition,
                )
            })
            .collect::<Vec<_>>();
        let transferred = f
            .storage
            .append_seating_command(&entries, &f.operator, Some(&revision), |_| true)
            .await
            .unwrap();
        let state = transferred.projection.task(&task).unwrap();
        assert_eq!(state.task().member, successor);
        assert_eq!(state.reports()[0].by, f.worker);
    } else {
        let mut bind = f.event(
            "bind",
            "bind",
            LedgerActor::default(),
            RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: f.worker_binding.session_id.clone(),
                    token_digest: [7; 32],
                    native_session_id: Some("native".into()),
                },
            },
        );
        bind.node_id = Some(f.worker_binding.node_id.clone());
        f.storage
            .append_worker_delivery_evidence_for_offer(&bind, Some("generation"), || Ok(()))
            .await
            .unwrap();
        let lease = if case == ReceiptlessClose::Active {
            60_000
        } else {
            1
        };
        f.storage
            .append_delivery_input_admission(
                &delivery,
                &f.worker_binding.node_id,
                DeliveryInputBinding {
                    generation: "generation",
                    expected_session_id: &f.worker_binding.session_id,
                    bind_event_id: "bind",
                },
                (lease, 1),
                || Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        if case != ReceiptlessClose::Active {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
    let close = f.event(
        "close",
        "close",
        member_actor(&f.lead, "coordinator", &f.lead_binding),
        RunTransition::CloseTask {
            by: f.lead.clone(),
            task: task.clone(),
        },
    );
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let close_with = |entry| {
        f.storage
            .append_task_close(entry, &f.lead_binding, |_, _, _, _| Ok(()))
    };
    match case {
        ReceiptlessClose::Expired => {
            assert!(matches!(
                f.storage
                    .append_task_close(&close, &f.lead_binding, |_, _, deadline, _| {
                        Err(LedgerError::DeliveryTransition(
                            TransitionError::DeliveryInputLeaseActive {
                                abandon_after_ms: deadline,
                            },
                        ))
                    })
                    .await,
                Err(LedgerError::DeliveryTransition(
                    TransitionError::DeliveryInputLeaseActive { .. }
                ))
            ));
            assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
            let conflicting_event = NewLedgerEvent {
                event_id: "result".into(),
                ..close.clone()
            };
            assert!(close_with(&conflicting_event).await.is_err());
            assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);

            let recorded = close_with(&close).await.unwrap();
            assert!(recorded.projection.task(&task).unwrap().is_closed());
            assert!(!recorded.projection.delivery_is_pending(&delivery));
            assert!(recorded.projection.delivery_receipts(&delivery).is_empty());
            assert_eq!(close_with(&close).await.unwrap(), recorded);
            let after = f.storage.read_run_events(&f.run).await.unwrap();
            assert_eq!(&after[..before.len()], before);
            let [abandoned, closed] = &after[before.len()..] else {
                panic!("expected abandonment and close");
            };
            assert!(
                matches!(&abandoned.entry.event.transition, RunTransition::AbandonDeliveryInput { delivery: id, .. } if id == &delivery)
            );
            assert!(
                matches!(&closed.entry.event.transition, RunTransition::CloseTask { task: id, .. } if id == &task)
            );
            assert_eq!(abandoned.entry.actor.member.as_ref(), Some(&f.lead));
            let result = before
                .iter()
                .find(|row| {
                    matches!(
                        row.entry.event.transition,
                        RunTransition::RecordReport { .. }
                    )
                })
                .unwrap();
            assert_eq!(
                f.storage
                    .read_report_bodies(&f.run, &[result.sequence])
                    .await
                    .unwrap()
                    .get(&result.sequence)
                    .map(String::as_str),
                Some("Observed Result")
            );
            return;
        }
        ReceiptlessClose::NoResult => assert_eq!(
            close_with(&close).await.unwrap_err(),
            LedgerError::DeliveryTransition(TransitionError::DeliveryInputUnresolved { delivery })
        ),
        ReceiptlessClose::Active => assert!(matches!(
            close_with(&close).await.unwrap_err(),
            LedgerError::DeliveryTransition(TransitionError::DeliveryInputLeaseActive { .. })
        )),
        ReceiptlessClose::Reassigned => assert_eq!(
            close_with(&close).await.unwrap_err(),
            LedgerError::TaskClosure(TransitionError::ResultRequired)
        ),
    }
    assert_eq!(
        f.storage.read_run_events(&f.run).await.unwrap(),
        before,
        "{case:?}"
    );
}

#[tokio::test]
async fn managed_restart_rejects_an_unsettled_message_for_either_provider() {
    use azami_formation::message::MessageRoute;
    use azami_storage::{
        managed_restart::{ExitedLaunch, RestartIntent},
        messages::{DirectMessageOutcome, MessageScope},
    };
    use sha2::{Digest, Sha256};

    #[derive(Clone, Copy, Debug)]
    enum Arrival {
        Reservation,
        Claim,
        Transfer,
    }
    let codex = r#"["herdr:codex","codex","old-thread"]"#;
    for (session, arrival) in [
        (codex, Arrival::Reservation),
        ("claude:tty:42:123:old-thread", Arrival::Reservation),
        (codex, Arrival::Claim),
        (codex, Arrival::Transfer),
    ] {
        let db = tempfile::tempdir().unwrap();
        let storage = Storage::connect(&format!(
            "sqlite://{}?mode=rwc",
            db.path().join("ledger.sqlite").display()
        ))
        .await
        .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let f = Fixture::with_worker_binding(
            db,
            storage,
            RunId("run".into()),
            SeatBinding {
                session_id: session.into(),
                ..binding("worker")
            },
        )
        .await;
        let origin = "https://fixture.invalid";
        let token = [2; 32];
        azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, "node", origin, &token)
            .await
            .unwrap();
        let launch = ExitedLaunch {
            parent: "parent".into(),
            session: session.into(),
        };
        let reserve = || {
            f.storage.managed_restart_request(
                ("restart", &f.worker),
                (&f.run, &f.lead, &f.lead_binding, (origin, &token)),
                Some(RestartIntent {
                    origin,
                    successor_session: "successor-session",
                    successor_member: "successor",
                }),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
        };
        let claim = || {
            f.storage.claim_managed_restart(
                ("node", &f.worker_binding.pane_id),
                (origin, &token),
                &launch,
                |_, _| async { Some(()) },
            )
        };
        if !matches!(arrival, Arrival::Reservation) {
            assert_eq!(reserve().await.unwrap().unwrap().phase, "reserved");
        }
        if matches!(arrival, Arrival::Transfer) {
            assert_eq!(claim().await.unwrap().unwrap().phase, "claimed");
        }

        let scope = MessageScope {
            team: &f.run,
            member: &f.lead,
            binding: &f.lead_binding,
            credential: (origin, &token),
            confirm_live: &|_| Ok(()),
            commit_gate: None,
        };
        let body = b"Message for the original conversation";
        let prepared = f
            .storage
            .prepare_message(
                scope,
                MessageRoute::OwnMember(f.worker.clone()),
                Sha256::digest(body).into(),
            )
            .await
            .unwrap();
        let written = f
            .storage
            .submit_direct_message(scope, &prepared.command_id, body, || Ok(()))
            .await
            .unwrap();
        if session == codex {
            let window = "worker-window";
            let delivery = format!("delivery:{}", written.receipt.id);
            f.storage
                .remember_direct_window("node", &f.worker_binding.pane_id, session, window)
                .await
                .unwrap();
            assert!(
                f.storage
                    .claim_direct_offer(&delivery, "node", window, session, &f.worker, "feedface")
                    .await
                    .unwrap()
                    .is_some()
            );
            assert!(
                f.storage
                    .record_direct_message_outcome(
                        &delivery,
                        "node",
                        (window, None),
                        (origin, &token),
                        DirectMessageOutcome::CodexAwaitingPickup
                    )
                    .await
                    .unwrap()
                    .0
            );
        }

        match arrival {
            Arrival::Reservation => {
                let actual = reserve().await;
                assert!(
                    matches!(actual, Err(LedgerError::ManagedRestartWorkUnresolved)),
                    "{session}: {actual:?}"
                );
            }
            Arrival::Claim => assert!(claim().await.unwrap().is_none()),
            Arrival::Transfer => {
                let replacement = SeatBinding {
                    session_id: "replacement-provider-binding".into(),
                    ..f.worker_binding.clone()
                };
                let stopped = f
                    .storage
                    .complete_managed_restart(
                        "node",
                        (origin, &token),
                        ("restart", &launch),
                        (&replacement, "successor-session"),
                        |_| async { Ok(()) },
                    )
                    .await
                    .unwrap();
                assert_eq!(stopped.phase, "unseated");
            }
        }
    }
}

#[tokio::test]
async fn managed_restart_claim_is_single_and_transfer_retires_old_seat() {
    let fixture = Fixture::new().await;
    let path = fixture._directory.path().join("ledger.sqlite");
    managed_restart_contract(fixture, &format!("sqlite://{}", path.display())).await;
}

#[tokio::test]
#[ignore = "requires a dedicated disposable PostgreSQL database supplied by CI"]
async fn postgres_managed_restart_claim_is_single_and_transfer_retires_old_seat() {
    let database = azami_storage::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let mut control = PgConnection::connect(&url).await.unwrap();
    sqlx::query("CREATE SCHEMA azami_managed_restart_test")
        .execute(&mut control)
        .await
        .unwrap();
    let mut isolated = url::Url::parse(&url).unwrap();
    isolated
        .query_pairs_mut()
        .append_pair("options", "-csearch_path=azami_managed_restart_test");
    let storage = Storage::connect(isolated.as_str()).await.unwrap();
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    managed_restart_contract(
        Fixture::with_storage(tempfile::tempdir().unwrap(), storage).await,
        isolated.as_str(),
    )
    .await;
    sqlx::query("DROP SCHEMA azami_managed_restart_test CASCADE")
        .execute(&mut control)
        .await
        .unwrap();
}

#[tokio::test]
async fn expired_managed_restart_releases_old_seat_without_parent_report() {
    use azami_storage::managed_restart::{ExitedLaunch, RestartIntent};

    for exchange_disconnected in [true, false] {
        let f = Fixture::new().await;
        let origin = "https://fixture.invalid";
        let token = [2; 32];
        let credential = (origin, &token);
        let actor = (&f.run, &f.lead, &f.lead_binding, credential);
        azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, "node", origin, &token)
            .await
            .unwrap();
        let launch = ExitedLaunch {
            parent: "parent".into(),
            session: f.worker_binding.session_id.clone(),
        };
        let request = ("restart", &f.worker);
        let intent = RestartIntent {
            origin,
            successor_session: "replacement-session",
            successor_member: "replacement",
        };
        f.storage
            .managed_restart_request(
                request,
                actor,
                Some(intent),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        f.storage
            .claim_managed_restart(
                ("node", &f.worker_binding.pane_id),
                credential,
                &launch,
                |_, _| async { Some(()) },
            )
            .await
            .unwrap()
            .unwrap();
        let replacement = SeatBinding {
            session_id: "replacement-provider-binding".into(),
            ..f.worker_binding.clone()
        };
        let started = ("restart", &launch);
        let successor = (&replacement, "replacement-session");
        if exchange_disconnected {
            let outcome = f
                .storage
                .complete_managed_restart("node", credential, started, successor, |_| async {
                    Err::<(), _>(LedgerError::TargetSessionIneligible)
                })
                .await;
            assert!(matches!(outcome, Err(LedgerError::TargetSessionIneligible)));
        }
        assert_eq!(
            f.storage
                .append_bound_member_command(&f.create_task(), &f.lead_binding)
                .await,
            Err(LedgerError::ManagedRestartPending)
        );

        let path = f._directory.path().join("ledger.sqlite");
        let mut connection = SqliteConnection::connect(&format!("sqlite://{}", path.display()))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE azami_managed_restarts SET expires_at = 0 WHERE command_id = 'restart'",
        )
        .execute(&mut connection)
        .await
        .unwrap();

        if exchange_disconnected {
            f.storage
                .append_bound_member_command(&f.create_task(), &f.lead_binding)
                .await
                .expect("a lost final exchange must release the old seat at expiry");
        }
        if !exchange_disconnected {
            let late = f
                .storage
                .complete_managed_restart(
                    "node",
                    credential,
                    started,
                    successor,
                    |_| -> std::future::Ready<Result<(), LedgerError>> {
                        panic!("a late Started must not verify or transfer an expired seat")
                    },
                )
                .await
                .unwrap();
            assert_eq!(late.phase, "unseated");
            f.storage
                .append_bound_member_command(&f.create_task(), &f.lead_binding)
                .await
                .expect("a replacement that exited before Started must release the old seat");
        }
        let observed = f
            .storage
            .managed_restart_request(
                request,
                actor,
                None,
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(observed.phase, "unseated", "no parent report is required");
    }
}

async fn managed_restart_contract(f: Fixture, database: &str) {
    use azami_storage::managed_restart::{ExitedLaunch, RestartIntent};
    let origin = "https://fixture.invalid";
    let token = [2; 32];
    azami_storage::test_fixtures::seed_enrolled_worker(&f.storage, "node", origin, &token)
        .await
        .unwrap();
    let launch = ExitedLaunch {
        parent: "parent".into(),
        session: f.worker_binding.session_id.clone(),
    };
    let intent = || RestartIntent {
        origin,
        successor_session: "replacement-session",
        successor_member: "replacement",
    };
    let actor = (&f.run, &f.lead, &f.lead_binding, (origin, &token));
    let previous_placement = f
        .storage
        .with_member_entry(
            azami_storage::MemberEntryQuery {
                binding: &f.worker_binding,
                team: Some(&f.run),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            (origin, &token),
            |mut seats| Ok(seats.pop().unwrap()),
        )
        .await
        .unwrap();
    let previous_scope = azami_storage::MemberReadScope {
        placement: &previous_placement,
        binding: &f.worker_binding,
        credential: (origin, &token),
        confirm_live: &|| Ok(()),
        proof_access: Some(azami_storage::MemberEntryAccess::ReadSnapshot),
    };
    assert!(
        f.storage
            .with_member_read_history(&f.run, previous_scope, |_, _| ())
            .await
            .is_ok()
    );
    let replacement = SeatBinding {
        window_id: None,
        session_id: "replacement-provider-binding".into(),
        ..f.worker_binding.clone()
    };
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("restart", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Ok(launch.clone()),
                |_| Err(LedgerError::FormationPreparationRejected),
            )
            .await,
        Err(LedgerError::FormationPreparationRejected)
    ));
    assert!(
        f.storage
            .managed_restart_request(
                ("restart", &f.worker),
                actor,
                None,
                None,
                |_| Ok(launch.clone()),
                |_| Ok(())
            )
            .await
            .unwrap()
            .is_none(),
        "a failed final proof check rolls back the reservation"
    );
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("restart", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Err(LedgerError::ManagedParentUnavailable),
                |_| Ok(()),
            )
            .await,
        Err(LedgerError::ManagedParentUnavailable)
    ));
    let gate = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    let (committed, resume) = f.storage.pause_owned_commit_completion();
    let selector = MemberId(format!("id={}", f.worker.0));
    let reservation = f.storage.managed_restart_request(
        ("restart", &selector),
        actor,
        Some(intent()),
        Some(&gate),
        |_| Ok(launch.clone()),
        |_| {
            assert!(
                gate.try_lock().is_err(),
                "generation replacement can enter during the final proof check"
            );
            Ok(())
        },
    );
    tokio::pin!(reservation);
    tokio::select! {
        biased;
        result = &mut reservation => panic!("reservation finished without the commit gate: {result:?}"),
        result = committed => result.unwrap(),
    }
    let mut replace_generation = std::pin::pin!(gate.lock());
    tokio::select! {
        biased;
        _ = &mut replace_generation => panic!("generation replaced while completing the reservation"),
        () = async {} => {}
    }
    resume.send(()).unwrap();
    let first = reservation.await.unwrap().unwrap();
    let _new_generation = replace_generation.await;
    drop(_new_generation);
    assert_eq!(first.phase, "reserved");
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("different-parent", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Ok(ExitedLaunch {
                    parent: "different-parent".into(),
                    ..launch.clone()
                }),
                |_| Ok(()),
            )
            .await,
        Err(LedgerError::CommandConflict)
    ));
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("restart", &f.worker),
                (&f.run, &f.worker, &f.worker_binding, (origin, &token)),
                None,
                None,
                |_| Err(LedgerError::ManagedParentUnavailable),
                |_| Ok(()),
            )
            .await,
        Err(LedgerError::RunActorRequired)
    ));
    assert_eq!(first.member_id, f.worker.0);
    let replay = f
        .storage
        .managed_restart_request(
            ("restart", &selector),
            actor,
            Some(intent()),
            None,
            |_| Ok(launch.clone()),
            |_| Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.successor_session, replay.successor_session);
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("competing", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(()),
            )
            .await,
        Err(LedgerError::CommandConflict)
    ));
    assert_eq!(
        f.storage
            .append_bound_member_command(&f.create_task(), &f.lead_binding)
            .await,
        Err(LedgerError::ManagedRestartPending)
    );

    let expire = "UPDATE azami_managed_restarts SET expires_at = 0 WHERE command_id = 'restart'";
    if database.starts_with("sqlite:") {
        let mut connection = SqliteConnection::connect(database).await.unwrap();
        sqlx::query(expire).execute(&mut connection).await.unwrap();
    } else {
        let mut connection = PgConnection::connect(database).await.unwrap();
        sqlx::query(expire).execute(&mut connection).await.unwrap();
    }

    assert_eq!(
        f.storage
            .managed_restart_request(
                ("restart", &f.worker),
                actor,
                None,
                None,
                |_| Ok(launch.clone()),
                |_| Ok(())
            )
            .await
            .unwrap()
            .unwrap()
            .phase,
        "closed"
    );
    assert_eq!(
        f.storage
            .managed_restart_request(
                ("renewed", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Ok(launch.clone()),
                |_| Ok(())
            )
            .await
            .unwrap()
            .unwrap()
            .phase,
        "reserved"
    );
    assert!(
        f.storage
            .claim_managed_restart(
                ("node", "another-window"),
                (origin, &token),
                &launch,
                |_, _| -> std::future::Ready<Option<()>> {
                    panic!("an exit for another target cannot claim this reservation")
                }
            )
            .await
            .unwrap()
            .is_none()
    );
    let different_conversation = ExitedLaunch {
        session: "another-conversation".into(),
        ..launch.clone()
    };
    assert!(
        f.storage
            .claim_managed_restart(
                ("node", &f.worker_binding.pane_id),
                (origin, &token),
                &different_conversation,
                |_, _| -> std::future::Ready<Option<()>> {
                    panic!("an exit for another conversation cannot claim this reservation")
                }
            )
            .await
            .unwrap()
            .is_none()
    );
    let claimed = f
        .storage
        .claim_managed_restart(
            ("node", &f.worker_binding.pane_id),
            (origin, &token),
            &launch,
            |_, _| async { Some(()) },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.phase, "claimed");
    assert_eq!(claimed.command_id, "renewed");
    assert!(matches!(
        f.storage
            .managed_restart_request(
                ("after-claim", &f.worker),
                actor,
                Some(intent()),
                None,
                |_| Ok(launch.clone()),
                |_| panic!("a conflicting INSERT must return before the final proof check")
            )
            .await,
        Err(LedgerError::CommandConflict)
    ));
    assert!(
        f.storage
            .claim_managed_restart(
                ("node", &f.worker_binding.pane_id),
                (origin, &token),
                &launch,
                |_, _| async { Some(()) }
            )
            .await
            .unwrap()
            .is_none()
    );
    let completed = f
        .storage
        .complete_managed_restart(
            "node",
            (origin, &token),
            ("renewed", &launch),
            (&replacement, "replacement-session"),
            |_| async { Err::<(), _>(LedgerError::TargetSessionIneligible) },
        )
        .await;
    assert!(
        matches!(completed, Err(LedgerError::TargetSessionIneligible)),
        "{completed:?}"
    );
    let completed = f
        .storage
        .complete_managed_restart(
            "node",
            (origin, &token),
            ("renewed", &launch),
            (&replacement, "replacement-session"),
            |_| async { Ok(()) },
        )
        .await
        .unwrap();
    assert_eq!(completed.phase, "seated");
    assert!(matches!(
        f.storage
            .with_member_read_history(&f.run, previous_scope, |_, _| ())
            .await,
        Err(LedgerError::FormationPreparationRejected)
    ));
    let repeated = f
        .storage
        .complete_managed_restart(
            "node",
            (origin, &token),
            ("renewed", &launch),
            (&replacement, "replacement-session"),
            |_| async { Err::<(), _>(LedgerError::CommandConflict) },
        )
        .await
        .unwrap();
    assert_eq!(repeated.successor_id, completed.successor_id);
    let late_disposition = f
        .storage
        .finish_managed_restart_unseated(
            "node",
            (origin, &token),
            ("renewed", &launch, "replacement-session"),
            false,
            || true,
        )
        .await
        .unwrap();
    assert_eq!(late_disposition.phase, "seated");
    // The command still names the Member that it replaced.
    for (target, found) in [
        (&f.worker, true),
        (&selector, true),
        (&MemberId("replacement".into()), false),
    ] {
        let inspected = f
            .storage
            .managed_restart_request(
                ("renewed", target),
                actor,
                None,
                None,
                |_| Err(LedgerError::ManagedParentUnavailable),
                |_| Ok(()),
            )
            .await
            .unwrap();
        assert_eq!(inspected.is_some(), found, "{target:?}");
    }
    let history = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        history
            .iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::ChangeSeat(SeatingChange::Transfer { .. })
            ))
            .count(),
        1
    );
    let run = Run::replay(
        &history
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(
        run.occupant(&RoleId("worker".into())),
        Some(&MemberId("replacement".into()))
    );
    assert_eq!(run.seat_binding(&f.worker), None);
}

async fn report_follows_coordinator(f: Fixture, connection: &mut ReportContractConnection) {
    use sha2::{Digest, Sha256};

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let mut event = f.event(
        "handover-report",
        "handover-report",
        member_actor(&f.worker, "worker", &f.worker_binding),
        RunTransition::RecordReport {
            task: TaskId("assignment".into()),
            report: Report {
                id: ReportId("report:handover".into()),
                kind: ReportKind::Progress,
                by: f.worker.clone(),
            },
        },
    );
    event.occurred_at = timestamp;
    let initial = f
        .storage
        .append_bound_member_report(&event, &f.worker_binding, "report for the coordinator")
        .await
        .unwrap();
    for (id, time) in [
        ("handover-expired", timestamp - 31 * 24 * 60 * 60 * 1_000),
        ("handover-purged", timestamp),
    ] {
        let extra = f.event(
            id,
            id,
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                task: TaskId("assignment".into()),
                report: Report {
                    id: ReportId(format!("report:{id}")),
                    kind: ReportKind::Progress,
                    by: f.worker.clone(),
                },
            },
        );
        f.storage
            .append_bound_member_report(
                &NewLedgerEvent {
                    occurred_at: time,
                    ..extra
                },
                &f.worker_binding,
                "history",
            )
            .await
            .unwrap();
    }
    const REMOVE_BODY: &str = "DELETE FROM azami_report_content WHERE event_sequence = (
        SELECT sequence FROM azami_ledger_events WHERE event_id = 'handover-purged'
    )";
    connection.execute(REMOVE_BODY, REMOVE_BODY).await;
    let candidates = connection.count(
        "SELECT count(*) FROM azami_direct_deliveries WHERE delivery_id LIKE 'delivery:report:handover%'",
    ).await;
    let live = f
        .storage
        .waiting_coordinator_deliveries(&f.run)
        .await
        .unwrap()
        .into_keys()
        .filter(|id| id.starts_with("delivery:report:handover"))
        .count();
    assert_eq!((candidates, live), (3, 1));
    println!("Report retarget read: {candidates} candidates, {live} deliverable");
    let report = "delivery:report:handover";
    let lookup = async |seat: &SeatBinding| {
        f.storage
            .waiting_direct_messages(&seat.node_id, Some(&seat.pane_id))
            .await
            .unwrap()
            .into_iter()
            .find(|item| item.delivery_id == report)
    };
    let origin = "http://127.0.0.1:54123";
    azami_storage::test_fixtures::seed_enrolled_worker(
        &f.storage,
        &f.lead_binding.node_id,
        origin,
        &[6; 32],
    )
    .await
    .unwrap();
    let window = "lead-window";
    f.storage
        .remember_direct_window(
            &f.lead_binding.node_id,
            &f.lead_binding.pane_id,
            &f.lead_binding.session_id,
            window,
        )
        .await
        .unwrap();
    let offered = f
        .storage
        .claim_direct_offer(
            report,
            &f.lead_binding.node_id,
            window,
            &f.lead_binding.session_id,
            &f.lead,
            "0123abcd",
        )
        .await
        .unwrap()
        .unwrap();
    assert!(lookup(&f.lead_binding).await.is_some());

    assert!(
        f.storage
            .record_direct_message_outcome(
                report,
                &f.lead_binding.node_id,
                (window, None),
                (origin, &[6; 32]),
                azami_storage::messages::DirectMessageOutcome::ReportNotSubmitted(
                    "Refused before input"
                ),
            )
            .await
            .unwrap()
            .0
    );

    let successor = MemberId("successor".into());
    let destination = binding("successor");
    let coordinator = RoleId("coordinator".into());
    let changes = [
        SeatingChange::Reseat {
            source: coordinator.clone(),
            destination: RoleId("former".into()),
            member: f.lead.clone(),
            binding: f.lead_binding.clone(),
        },
        SeatingChange::Add {
            role: coordinator.clone(),
            member: successor.clone(),
            binding: destination.clone(),
        },
    ];
    let revision = initial.projection.seating_revision(&changes);
    let mut entries = vec![f.event(
        "handover",
        "handover",
        LedgerActor::default(),
        RunTransition::SeatingPlanApplied {
            entries: changes.len(),
        },
    )];
    entries.extend(changes.into_iter().enumerate().map(|(i, change)| {
        f.event(
            &format!("handover-{i}"),
            "handover",
            LedgerActor::default(),
            RunTransition::ChangeSeat(change),
        )
    }));
    let moved = f
        .storage
        .append_seating_command(&entries, &f.operator, Some(&revision), |_| true)
        .await
        .unwrap();
    assert_eq!(moved.projection.occupant(&coordinator), Some(&successor));
    assert_eq!(
        moved.projection.seat_binding(&f.lead),
        Some(&f.lead_binding)
    );
    assert!(
        lookup(&f.lead_binding).await.is_none(),
        "the former coordinator's window must have no waiting Report"
    );
    let waiting = lookup(&destination)
        .await
        .expect("Report follows the coordinator");
    assert_eq!(waiting.recipient.member, successor);
    assert_eq!(waiting.body, "report for the coordinator");
    assert_eq!(
        connection.count("SELECT count(*) FROM azami_direct_deliveries
                          WHERE delivery_id IN ('delivery:report:handover-expired', 'delivery:report:handover-purged')
                            AND member_id = 'lead'").await,
        2,
        "retargeting leaves expired and purged Reports untouched",
    );
    assert!(
        f.storage
            .claim_direct_offer(
                report,
                &f.lead_binding.node_id,
                window,
                &f.lead_binding.session_id,
                &f.lead,
                &offered.0,
            )
            .await
            .unwrap()
            .is_none()
    );
    // A late start from the original window cannot complete the successor's Report.
    assert_eq!(
        f.storage
            .record_direct_start(
                &Sha256::digest(offered.0.as_bytes()).into(),
                &f.lead_binding.node_id,
                &f.lead_binding.session_id,
                ("fixture", &[0; 32]),
                |_| None,
            )
            .await
            .unwrap(),
        None
    );
    let old_window = "successor-old-window";
    f.storage
        .remember_direct_window(
            &destination.node_id,
            &destination.pane_id,
            &destination.session_id,
            old_window,
        )
        .await
        .unwrap();
    let old_offer = f
        .storage
        .claim_direct_offer(
            report,
            &destination.node_id,
            old_window,
            &destination.session_id,
            &successor,
            &offered.0,
        )
        .await
        .unwrap()
        .unwrap();
    assert_ne!(old_offer.0, offered.0);
    assert!(
        f.storage
            .record_direct_message_outcome(
                report,
                &destination.node_id,
                (old_window, None),
                (origin, &[6; 32]),
                azami_storage::messages::DirectMessageOutcome::InputUnknown("unknown"),
            )
            .await
            .unwrap()
            .0
    );
    let rebound = SeatBinding {
        window_id: Some("successor-new-window".into()),
        session_id: "new-session".into(),
        ..destination.clone()
    };
    let authority = azami_storage::RebindAuthority::Owner("operator");
    let (_, previous) = f
        .storage
        .read_rebind_placement(&f.run, &authority, &successor)
        .await
        .unwrap();
    f.storage
        .rebind_member(
            azami_storage::MemberRebind {
                run: &f.run,
                member: &successor,
                previous_placement: &previous,
                destination: &rebound,
                binding_revision: "fixture-rebind",
                command_id: "move-current",
                occurred_at: timestamp,
            },
            authority,
            |_| async { Ok(((), Ok(()))) },
        )
        .await
        .unwrap();
    f.storage
        .remember_direct_window(
            &rebound.node_id,
            &rebound.pane_id,
            &rebound.session_id,
            "successor-new-window",
        )
        .await
        .unwrap();
    let waiting = lookup(&rebound).await.unwrap();
    assert_eq!(waiting.recipient.member, successor);
    assert_eq!(waiting.window_id.as_deref(), Some("successor-new-window"));
    assert!(
        f.storage
            .claim_direct_offer(
                report,
                &rebound.node_id,
                "successor-new-window",
                &rebound.session_id,
                &successor,
                &old_offer.0,
            )
            .await
            .unwrap()
            .is_none(),
        "an uncertain Report cannot be submitted to the new window"
    );
    assert_eq!(
        connection
            .count(
                "SELECT count(*) FROM azami_direct_deliveries d
             JOIN azami_delivery_references r USING (delivery_id)
             WHERE d.delivery_id = 'delivery:report:handover'
               AND d.state = 'waiting' AND d.input_unknown = 1 AND d.reason = 'unknown'
               AND r.direct_window = 'successor-old-window' AND r.direct_reference IS NOT NULL"
            )
            .await,
        1,
        "the original outcome and active reference must survive reseating"
    );

    let pending = NewLedgerEvent {
        occurred_at: timestamp,
        ..f.event(
            "handover-pending",
            "handover-pending",
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                task: TaskId("assignment".into()),
                report: Report {
                    id: ReportId("report:handover-pending".into()),
                    kind: ReportKind::Progress,
                    by: f.worker.clone(),
                },
            },
        )
    };
    f.storage
        .append_bound_member_report(&pending, &f.worker_binding, "Report not yet offered")
        .await
        .unwrap();

    let next = MemberId("next-coordinator".into());
    let next_seat = binding("next-coordinator");
    let change = SeatingChange::Transfer {
        role: coordinator,
        outgoing: successor,
        successor: next.clone(),
        binding: next_seat.clone(),
        tasks: vec![],
    };
    let rows = f.storage.read_run_events(&f.run).await.unwrap();
    let events = rows
        .into_iter()
        .map(|row| row.entry.event)
        .collect::<Vec<_>>();
    let projection = Run::replay(&events).unwrap();
    let revision = projection.seating_revision(std::slice::from_ref(&change));
    f.storage
        .append_seating_command(
            &[
                f.event(
                    "new-lead",
                    "new-lead",
                    LedgerActor::default(),
                    RunTransition::SeatingPlanApplied { entries: 1 },
                ),
                f.event(
                    "new-lead-seat",
                    "new-lead",
                    LedgerActor::default(),
                    RunTransition::ChangeSeat(change),
                ),
            ],
            &f.operator,
            Some(&revision),
            |_| true,
        )
        .await
        .unwrap();
    assert!(lookup(&next_seat).await.is_none());
    let waiting = f
        .storage
        .waiting_direct_messages(&next_seat.node_id, Some(&next_seat.pane_id))
        .await
        .unwrap()
        .into_iter()
        .find(|item| item.delivery_id == "delivery:report:handover-pending")
        .expect("the unclaimed Report follows the replacement Member");
    assert_eq!(waiting.recipient.member, next);
    assert_eq!(waiting.body, "Report not yet offered");

    let healthy = NewLedgerEvent {
        occurred_at: timestamp,
        ..f.event(
            "handover-healthy",
            "handover-healthy",
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                task: TaskId("assignment".into()),
                report: Report {
                    id: ReportId("report:handover-healthy".into()),
                    kind: ReportKind::Progress,
                    by: f.worker.clone(),
                },
            },
        )
    };
    f.storage
        .append_bound_member_report(&healthy, &f.worker_binding, "healthy Report")
        .await
        .unwrap();
    const CORRUPT_REPORT: &str = "UPDATE azami_ledger_events SET transition = '{}'
                                  WHERE event_id = 'handover-pending'";
    connection.execute(CORRUPT_REPORT, CORRUPT_REPORT).await;
    let waiting = f
        .storage
        .waiting_direct_messages_for_window(&next_seat.node_id, None, None)
        .await
        .unwrap();
    assert!(
        waiting
            .ready
            .iter()
            .any(|row| row.delivery_id == "delivery:report:handover-healthy")
    );
    assert_eq!(waiting.malformed.len(), 1);
    assert_eq!(
        waiting.malformed[0].delivery_id,
        "delivery:report:handover-pending"
    );
    assert!(matches!(
        waiting.malformed[0].error,
        azami_storage::messages::DirectDeliveryDecodeError::ReportEvent
    ));
}
