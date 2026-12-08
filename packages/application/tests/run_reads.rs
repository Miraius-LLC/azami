use std::sync::Arc;

use azami_application::{InitialSeating, ReadRunError, RunLifecycle, RunPrincipal, SeatingCommand};
use azami_formation::{
    Assignment, AssignmentId, FormationDefinition, MemberId, RoleId, RunEvent, RunId, RunStart,
    RunTransition, SeatBinding, SeatingActor, SeatingChange,
};
use azami_storage::{LedgerActor, MigrationMode, NewLedgerEvent, Storage};

#[tokio::test]
async fn reads_committed_work_without_delivery_and_pages_only_the_recipient() {
    let storage = Arc::new(Storage::connect("sqlite://:memory:").await.unwrap());
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap().unwrap();
    let lifecycle = RunLifecycle::new(storage.clone());
    let run = RunId("run".into());
    let lead = MemberId("lead".into());
    let member = MemberId("member".into());
    let member_role = RoleId("member".into());
    let binding = |pane: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: pane.into(),
        session_id: format!("session-{pane}"),
    };
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let start = SeatingCommand {
        run: &run,
        command_id: "start",
        occurred_at: 0,
        actor: &actor,
    };
    lifecycle.start_with_seating(
        &start,
        InitialSeating {
            start: RunStart {
                definition: FormationDefinition::from_toml(
                    "version = 1\nid = 'team'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n[[roles]]\nid = 'member'\n",
                ).unwrap(),
                definition_digest: "fixture-digest".into(),
                azami_version: "0.0.2".into(),
                policy_version: "1".into(),
            },
            operator_id: "operator".into(),
            communication_tag: None,
            source_run: None,
            seats: vec![
                SeatingChange::Add { role: RoleId("lead".into()), member: lead.clone(), binding: binding("lead") },
                SeatingChange::Add { role: member_role.clone(), member: member.clone(), binding: binding("member") },
            ],
        },
        |_| true,
    ).await.unwrap();
    for index in 0..53 {
        let id = format!("task-{index}");
        let recipient = if index == 0 || index == 51 {
            &lead
        } else {
            &member
        };
        storage
            .append_run_event(&NewLedgerEvent {
                event_id: id.clone(),
                occurred_at: index,
                source_at: None,
                actor: LedgerActor {
                    member: Some(lead.clone()),
                    ..Default::default()
                },
                node_id: None,
                command_id: Some(id.clone()),
                causation_id: None,
                event: RunEvent {
                    run: run.clone(),
                    transition: RunTransition::IssueAssignment {
                        by: lead.clone(),
                        assignment: Assignment {
                            id: AssignmentId(id),
                            member: recipient.clone(),
                            summary: "Review the change".into(),
                            touching: Vec::new(),
                            acceptance: vec!["Record the result".into()],
                        },
                    },
                },
            })
            .await
            .unwrap();
    }

    let operator = RunPrincipal::deployment_operator();
    let principal = RunPrincipal::Member {
        run: run.clone(),
        member: member.clone(),
        role: member_role,
        binding: binding("member"),
    };
    let status = lifecycle.read_status(&operator, &run).await.unwrap();
    assert_eq!(status.formation_id, "team");
    assert_eq!(status.seated_roles, 2);
    assert_eq!(status.open_assignments, 53);
    assert!(!status.ended);
    assert_eq!(
        lifecycle.read_status(&principal, &run).await.unwrap(),
        status
    );

    let first = lifecycle
        .read_inbox(&principal, &run, &member, 0)
        .await
        .unwrap();
    assert_eq!(first.entries.len(), 50);
    assert_eq!(first.entries[0].assignment.0, "task-1");
    assert_eq!(first.entries[49].assignment.0, "task-50");
    let second = lifecycle
        .read_inbox(&principal, &run, &member, first.next_after.unwrap())
        .await
        .unwrap();
    assert_eq!(second.entries.len(), 1);
    assert_eq!(second.entries[0].command_id.as_deref(), Some("task-52"));
    assert_eq!(second.entries[0].sequence, status.ledger_sequence);
    assert_eq!(second.entries[0].summary, "Review the change");
    assert_eq!(second.entries[0].acceptance, ["Record the result"]);
    assert_eq!(second.next_after, None);

    assert!(matches!(
        lifecycle.read_inbox(&principal, &run, &member, -1).await,
        Err(ReadRunError::InvalidCursor)
    ));
    assert!(matches!(
        lifecycle.read_inbox(&principal, &run, &lead, 0).await,
        Err(ReadRunError::Load(_))
    ));
    assert!(matches!(
        lifecycle.read_inbox(&operator, &run, &member, 0).await,
        Err(ReadRunError::Load(_))
    ));
    assert!(matches!(
        lifecycle
            .read_status(&principal, &RunId("other-run".into()))
            .await,
        Err(ReadRunError::Load(_))
    ));
}
