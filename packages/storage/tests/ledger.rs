use azami_formation::{
    Assignment, AssignmentId, FormationDefinition, MemberId, Report, ReportId, ReportKind, RoleId,
    RunEvent, RunId, RunStart, RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_storage::{LedgerActor, LedgerError, MigrationMode, NewLedgerEvent, Storage};
use sqlx::{Connection, SqliteConnection};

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
    async fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ledger.sqlite");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        storage.migrate(MigrationMode::Explicit).await.unwrap();
        let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
        let fixture = Self {
            _directory: directory,
            storage,
            run: RunId("run".into()),
            operator: SeatingActor::Operator {
                operator_id: "operator".into(),
            },
            lead: MemberId("lead".into()),
            worker: MemberId("worker".into()),
            lead_binding: binding("lead"),
            worker_binding: binding("worker"),
        };
        let start = RunStart {
            definition: FormationDefinition::from_toml(
                "version = 1\nid = 'team'\ncoordinator = 'coordinator'\n[[roles]]\nid = 'coordinator'\n[[roles]]\nid = 'worker'\n",
            ).unwrap(),
            definition_digest: "fixture-digest".into(),
            azami_version: "0.0.2".into(),
            policy_version: "1".into(),
        };
        let initial = [
            fixture.event(
                "start",
                "start",
                LedgerActor::default(),
                RunTransition::StartWithSeating {
                    start,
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

    fn assign(&self) -> NewLedgerEvent {
        self.event(
            "assign",
            "assign",
            member_actor(&self.lead, "coordinator", &self.lead_binding),
            RunTransition::IssueAssignment {
                by: self.lead.clone(),
                assignment: Assignment {
                    id: AssignmentId("assignment".into()),
                    member: self.worker.clone(),
                    summary: "Check the example".into(),
                    touching: vec![],
                    acceptance: vec!["The example runs".into()],
                },
            },
        )
    }
}

fn binding(name: &str) -> SeatBinding {
    SeatBinding {
        node_id: "node".into(),
        pane_id: format!("pane-{name}"),
        session_id: format!("session-{name}"),
    }
}

fn member_actor(member: &MemberId, role: &str, binding: &SeatBinding) -> LedgerActor {
    LedgerActor {
        member: Some(member.clone()),
        role: Some(RoleId(role.into())),
        session_id: Some(binding.session_id.clone()),
    }
}

#[tokio::test]
async fn rejects_stale_member_bindings_for_new_assign_and_report_writes() {
    let f = Fixture::new().await;
    let assign = f.assign();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let wrong_node = SeatBinding {
        node_id: "other-node".into(),
        ..f.lead_binding.clone()
    };
    assert_eq!(
        f.storage
            .append_bound_member_command(&assign, &wrong_node)
            .await,
        Err(LedgerError::SeatBindingChanged),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let assigned = f
        .storage
        .append_bound_member_command(&assign, &f.lead_binding)
        .await
        .unwrap();

    let report = f.event(
        "report",
        "report",
        member_actor(&f.worker, "worker", &f.worker_binding),
        RunTransition::RecordReport {
            assignment: AssignmentId("assignment".into()),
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
        assignments: vec![AssignmentId("assignment".into())],
    }];
    let mut transfer = changes[0].clone();
    let SeatingChange::Transfer { assignments, .. } = &mut transfer else {
        unreachable!()
    };
    assignments.clear();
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
                assignment: AssignmentId("assignment".into()),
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
            .append_bound_member_command(&report, &f.worker_binding)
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
            assignment: AssignmentId("assignment".into()),
            report: Report {
                id: ReportId("result".into()),
                kind: ReportKind::Result,
                by: replacement,
            },
        },
    );
    f.storage
        .append_bound_member_command(&successor_report, &replacement_binding)
        .await
        .unwrap();
}

#[tokio::test]
async fn end_requires_the_run_owner_or_current_coordinator() {
    let f = Fixture::new().await;
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let other_operator = SeatingActor::Operator {
        operator_id: "other-operator".into(),
    };
    let assignee = SeatingActor::Member {
        member: f.worker.clone(),
        role: RoleId("worker".into()),
        session_id: f.worker_binding.session_id.clone(),
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    for (actor, binding) in [
        (&other_operator, None),
        (&assignee, Some(&f.worker_binding)),
    ] {
        assert_eq!(
            f.storage.append_run_end(&end, actor, binding).await,
            Err(LedgerError::RunActorRequired),
        );
        assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    }

    let ended = f
        .storage
        .append_run_end(&end, &f.operator, None)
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
            .append_run_end(&another_end, &f.operator, None)
            .await,
        Err(LedgerError::RunEnded),
    );
}

#[tokio::test]
async fn ends_once_with_tagged_provenance_and_preserves_the_command_result() {
    let f = Fixture::new().await;
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let actor = SeatingActor::Member {
        member: f.lead.clone(),
        role: RoleId("coordinator".into()),
        session_id: f.lead_binding.session_id.clone(),
    };
    let wrong_pane = SeatBinding {
        pane_id: "other-pane".into(),
        ..f.lead_binding.clone()
    };
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(
        f.storage
            .append_run_end(&end, &actor, Some(&wrong_pane))
            .await,
        Err(LedgerError::SeatBindingChanged),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    let ended = f
        .storage
        .append_run_end(&end, &actor, Some(&f.lead_binding))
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
            .append_run_end(&end, &actor, Some(&f.lead_binding))
            .await
            .unwrap(),
        ended
    );
    assert_eq!(
        f.storage
            .append_bound_member_command(&f.assign(), &f.lead_binding)
            .await,
        Err(LedgerError::RunEnded),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), records);
}

#[tokio::test]
async fn operator_cannot_end_while_an_assignment_is_open() {
    let f = Fixture::new().await;
    f.storage
        .append_bound_member_command(&f.assign(), &f.lead_binding)
        .await
        .unwrap();
    let before = f.storage.read_run_events(&f.run).await.unwrap();
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    assert_eq!(
        f.storage.append_run_end(&end, &f.operator, None).await,
        Err(LedgerError::RunHasOpenAssignments),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
}

#[tokio::test]
async fn assignment_creation_and_operator_termination_cannot_both_commit() {
    let f = Fixture::new().await;
    let initial = f.storage.read_run_events(&f.run).await.unwrap();
    let end = f.event("end", "end", LedgerActor::default(), RunTransition::End);
    let assign = f.assign();
    let (assigned, ended) = tokio::join!(
        f.storage
            .append_bound_member_command(&assign, &f.lead_binding),
        f.storage.append_run_end(&end, &f.operator, None),
    );
    let recorded = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(recorded.len(), initial.len() + 1);
    let last = recorded.last().unwrap();
    match (assigned, ended) {
        (Ok(_), Err(LedgerError::RunHasOpenAssignments)) => {
            assert!(matches!(
                last.entry.event.transition,
                RunTransition::IssueAssignment { .. }
            ));
        }
        (Err(LedgerError::RunEnded), Ok(result)) => {
            assert!(result.projection.is_ended());
            assert_eq!(last.seating_actor, Some(f.operator));
        }
        other => panic!("the competing commands must serialize, got {other:?}"),
    }
}

#[tokio::test]
async fn report_content_keeps_legacy_reports_readable_and_retries_the_original_body() {
    let f = Fixture::new().await;
    f.storage
        .append_bound_member_command(&f.assign(), &f.lead_binding)
        .await
        .unwrap();

    let report = |id: &str| {
        f.event(
            id,
            id,
            member_actor(&f.worker, "worker", &f.worker_binding),
            RunTransition::RecordReport {
                assignment: AssignmentId("assignment".into()),
                report: Report {
                    id: ReportId(id.into()),
                    kind: ReportKind::Progress,
                    by: f.worker.clone(),
                },
            },
        )
    };
    let legacy = f
        .storage
        .append_bound_member_command(&report("legacy"), &f.worker_binding)
        .await
        .unwrap();
    let report = report("with-content");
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

    let mut connection = SqliteConnection::connect(&format!(
        "sqlite://{}",
        f._directory.path().join("ledger.sqlite").display(),
    ))
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER reject_report_content BEFORE INSERT ON azami_report_content
         BEGIN SELECT RAISE(ABORT, 'simulated content write failure'); END",
    )
    .execute(&mut connection)
    .await
    .unwrap();
    assert_eq!(
        f.storage
            .append_bound_member_report(&report, &f.worker_binding, "valid body")
            .await,
        Err(LedgerError::Write),
    );
    assert_eq!(f.storage.read_run_events(&f.run).await.unwrap(), before);
    sqlx::query("DROP TRIGGER reject_report_content")
        .execute(&mut connection)
        .await
        .unwrap();
    let body = "é".repeat(32 * 1024);
    let result = f
        .storage
        .append_bound_member_report(&report, &f.worker_binding, &body)
        .await
        .unwrap();
    let events = f.storage.read_run_events(&f.run).await.unwrap();
    assert_eq!(events[events.len() - 2].schema_version, 1);
    assert_eq!(events.last().unwrap().schema_version, 2);
    let bodies = f
        .storage
        .read_report_bodies(&f.run, &[legacy.sequences[0], result.sequences[0]])
        .await
        .unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[&result.sequences[0]], body);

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

    sqlx::query("DELETE FROM azami_report_content")
        .execute(&mut connection)
        .await
        .unwrap();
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
}
