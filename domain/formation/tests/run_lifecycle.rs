use azami_formation::{
    FormationDefinition, MemberId, ReplayError, Report, ReportId, ReportKind, RoleId, Run,
    RunEvent, RunId, RunStart, RunTransition, Task, TaskId, TransitionError,
};
use proptest::prelude::*;

fn member(id: &str) -> MemberId {
    MemberId(id.into())
}

fn work(acceptance: &[&str]) -> Task {
    Task {
        id: TaskId("docs".into()),
        member: member("writer"),
        summary: "Read the guide".into(),
        touching: vec![],
        acceptance: acceptance
            .iter()
            .map(|criterion| (*criterion).into())
            .collect(),
    }
}

fn event(transition: RunTransition) -> RunEvent {
    RunEvent {
        run: RunId("run-one".into()),
        transition,
    }
}

fn seat(id: &str, role: &str) -> RunEvent {
    event(RunTransition::SeatMember {
        member: member(id),
        role: RoleId(role.into()),
    })
}

fn history() -> Vec<RunEvent> {
    let definition = FormationDefinition::from_toml(
        r#"
version = 1
id = "team"
coordinator = "lead"
[[roles]]
id = "lead"
[[roles]]
id = "writer"
"#,
    )
    .unwrap();
    vec![
        event(RunTransition::Start(Box::new(RunStart {
            definition,
            definition_digest: "example-digest".into(),
            azami_version: "0.1.0".into(),
            policy_version: "1".into(),
            enrolled_create: None,
        }))),
        seat("coordinator", "lead"),
        seat("writer", "writer"),
    ]
}

fn issue(by: &str, acceptance: &[&str]) -> RunEvent {
    event(RunTransition::IssueTask {
        by: member(by),
        task: work(acceptance),
    })
}

fn acknowledge(by: &str) -> RunEvent {
    event(RunTransition::AcknowledgeTask {
        by: member(by),
        task: work(&[]).id,
    })
}

fn report(kind: ReportKind, id: &str) -> RunEvent {
    event(RunTransition::RecordReport {
        task: work(&[]).id,
        report: Report {
            by: member("writer"),
            id: ReportId(id.into()),
            kind,
        },
    })
}

fn close(by: &str) -> RunEvent {
    event(RunTransition::CloseTask {
        by: member(by),
        task: work(&[]).id,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn repeated_replay_matches_live_projection(
        progress_count in 0_usize..8,
        acknowledge_first in any::<bool>(),
        close_with_result in any::<bool>(),
    ) {
        let mut events = history();
        let mut live = Run::replay(&events).unwrap();
        let mut transitions = vec![issue("coordinator", &["Check the guide"])];
        if acknowledge_first {
            transitions.push(acknowledge("writer"));
        }
        transitions.extend(
            (0..progress_count).map(|index| report(ReportKind::Progress, &format!("progress-{index}"))),
        );
        if !acknowledge_first {
            transitions.push(acknowledge("writer"));
        }
        if close_with_result {
            transitions.push(report(ReportKind::Result, "result"));
            transitions.push(close("coordinator"));
        }
        for transition in transitions {
            live.apply(&transition).unwrap();
            events.push(transition);
        }

        for _ in 0..3 {
            let rebuilt = Run::replay(&events).unwrap();
            prop_assert_eq!(&rebuilt, &live);
        }
    }
}

#[test]
fn rebuilds_seating_assignment_and_reports_from_ordered_events() {
    let mut events = history();
    let mut run = Run::replay(&events).unwrap();
    for next in [
        issue("coordinator", &["Find outdated steps"]),
        acknowledge("writer"),
        report(ReportKind::Progress, "progress"),
        report(ReportKind::Result, "result"),
    ] {
        run.apply(&next).unwrap();
        events.push(next);
    }
    let id = work(&[]).id;
    let open = run.task(&id).unwrap();
    assert!(open.task().touching.is_empty());
    assert!(open.is_acknowledged());
    assert!(!open.is_closed());
    assert_eq!(open.reports().len(), 2);
    assert_eq!(run, Run::replay(&events).unwrap());

    let closed = close("coordinator");
    run.apply(&closed).unwrap();
    events.push(closed);
    assert_eq!(run, Run::replay(&events).unwrap());
    let closed = run.task(&id).unwrap();
    assert!(closed.is_closed());
    assert_eq!(closed.reports()[1].id, ReportId("result".into()));
}

#[test]
fn rejects_invalid_events_without_changing_the_projection() {
    let mut run = Run::replay(&history()).unwrap();
    let mut other_run = issue("coordinator", &["Read the guide"]);
    other_run.run = RunId("another-run".into());
    let mut unseated_target = work(&["Read the guide"]);
    unseated_target.member = member("visitor");
    let mut blank_summary = work(&[]);
    blank_summary.summary = "   ".into();
    let rejected = [
        (other_run, TransitionError::WrongRun),
        (
            issue("writer", &["Read the guide"]),
            TransitionError::CoordinatorRequired,
        ),
        (
            event(RunTransition::IssueTask {
                by: member("coordinator"),
                task: blank_summary,
            }),
            TransitionError::InvalidTask,
        ),
        (issue("coordinator", &["   "]), TransitionError::InvalidTask),
        (
            event(RunTransition::IssueTask {
                by: member("coordinator"),
                task: unseated_target,
            }),
            TransitionError::MemberNotSeated,
        ),
        (seat("visitor", "unknown"), TransitionError::UnknownRole),
        (seat("writer", "lead"), TransitionError::DuplicateMember),
    ];
    for (next, expected) in rejected {
        let before = run.clone();
        assert_eq!(run.apply(&next), Err(expected));
        assert_eq!(run, before);
    }

    let issued = issue("coordinator", &["Read the guide"]);
    run.apply(&issued).unwrap();
    let before = run.clone();
    assert_eq!(run.apply(&issued), Err(TransitionError::DuplicateTask));
    assert_eq!(
        run.apply(&acknowledge("coordinator")),
        Err(TransitionError::AssigneeRequired)
    );
    assert_eq!(
        run.apply(&close("coordinator")),
        Err(TransitionError::ResultRequired)
    );
    assert_eq!(run, before);

    run.apply(&acknowledge("writer")).unwrap();
    assert_eq!(
        run.apply(&acknowledge("writer")),
        Err(TransitionError::AlreadyAcknowledged)
    );
    run.apply(&report(ReportKind::Result, "result")).unwrap();
    assert_eq!(
        run.apply(&report(ReportKind::Result, "result")),
        Err(TransitionError::DuplicateReport)
    );
    assert_eq!(
        run.apply(&close("writer")),
        Err(TransitionError::CoordinatorRequired)
    );
    run.apply(&close("coordinator")).unwrap();
    assert_eq!(
        run.apply(&report(ReportKind::Progress, "late")),
        Err(TransitionError::TaskClosed)
    );
}

#[test]
fn seating_a_successor_transfers_coordinator_authority() {
    let mut events = history();
    events.push(seat("successor", "lead"));
    let mut run = Run::replay(&events).unwrap();
    assert_eq!(
        run.occupant(&RoleId("lead".into())),
        Some(&member("successor"))
    );
    assert_eq!(
        run.apply(&issue("coordinator", &["Read the guide"])),
        Err(TransitionError::CoordinatorRequired)
    );
    run.apply(&issue("successor", &["Read the guide"])).unwrap();
}

#[test]
fn replay_rejects_an_empty_or_invalid_history_at_the_first_error() {
    assert_eq!(Run::replay(&[]), Err(ReplayError::MissingStart));
    assert_eq!(
        Run::replay(&[acknowledge("writer")]),
        Err(ReplayError::MissingStart),
    );
    let mut events = history();
    events.push(acknowledge("writer"));
    events.push(issue("coordinator", &["Read the guide"]));
    assert_eq!(
        Run::replay(&events),
        Err(ReplayError::InvalidEvent {
            index: 3,
            source: TransitionError::UnknownTask,
        }),
    );
}

#[test]
fn displaced_member_cannot_acknowledge_or_report() {
    let mut run = Run::replay(&history()).unwrap();
    run.apply(&issue("coordinator", &["Read the guide"]))
        .unwrap();
    run.apply(&seat("successor", "writer")).unwrap();
    let before = run.clone();

    assert_eq!(
        run.apply(&acknowledge("writer")),
        Err(TransitionError::AssigneeRequired),
    );
    assert_eq!(
        run.apply(&report(ReportKind::Result, "old-assignee")),
        Err(TransitionError::AssigneeRequired),
    );
    assert_eq!(run, before);
}

#[test]
fn handover_preserves_reports_and_requires_the_coordinator_and_successor() {
    let mut events = history();
    let id = work(&[]).id;
    let mut run = Run::replay(&events).unwrap();
    for next in [
        issue("coordinator", &["Read the guide"]),
        acknowledge("writer"),
        report(ReportKind::Progress, "first"),
        seat("successor", "writer"),
    ] {
        run.apply(&next).unwrap();
        events.push(next);
    }

    let transfer = |by, successor| {
        event(RunTransition::HandoverTask {
            by: member(by),
            task: id.clone(),
            successor: member(successor),
        })
    };
    let ack_successor = event(RunTransition::AcknowledgeTask {
        by: member("successor"),
        task: id.clone(),
    });
    let successor_result = event(RunTransition::RecordReport {
        task: id.clone(),
        report: Report {
            id: ReportId("result".into()),
            by: member("successor"),
            kind: ReportKind::Result,
        },
    });
    let frozen = run.clone();
    for (next, error) in [
        (ack_successor.clone(), TransitionError::AssigneeRequired),
        (successor_result.clone(), TransitionError::AssigneeRequired),
        (
            transfer("successor", "successor"),
            TransitionError::CoordinatorRequired,
        ),
        (
            transfer("coordinator", "coordinator"),
            TransitionError::SuccessorRequired,
        ),
        (
            transfer("coordinator", "writer"),
            TransitionError::SuccessorRequired,
        ),
    ] {
        assert_eq!(run.apply(&next), Err(error));
        assert_eq!(run, frozen);
    }

    let handover = transfer("coordinator", "successor");
    run.apply(&handover).unwrap();
    events.push(handover);
    let state = run.task(&id).unwrap();
    assert_eq!(state.task().id, id);
    assert_eq!(state.task().member, member("successor"));
    assert!(!state.is_acknowledged());
    assert_eq!(state.reports()[0].by, member("writer"));

    // The successor can report before acknowledging.
    for next in [successor_result, ack_successor, close("coordinator")] {
        run.apply(&next).unwrap();
        events.push(next);
    }
    let state = run.task(&id).unwrap();
    assert_eq!(state.reports()[1].by, member("successor"));
    assert!(state.is_acknowledged());
    assert!(state.is_closed());
    assert_eq!(run, Run::replay(&events).unwrap());
    assert_eq!(
        run.apply(&transfer("coordinator", "successor")),
        Err(TransitionError::TaskClosed),
    );
}

#[test]
fn replay_preserves_read_only_and_editable_scope() {
    let mut events = history();
    let read_only = work(&["Read the guide"]);
    let mut editable = read_only.clone();
    editable.id = TaskId("edit-docs".into());
    editable.touching = vec!["README.md".into()];
    for task in [&read_only, &editable] {
        events.push(event(RunTransition::IssueTask {
            by: member("coordinator"),
            task: task.clone(),
        }));
    }

    let run = Run::replay(&events).unwrap();
    assert!(run.task(&read_only.id).unwrap().task().touching.is_empty());
    assert_eq!(
        run.task(&editable.id).unwrap().task().touching,
        ["README.md"],
    );
}

#[test]
fn rejects_an_invalid_formation_on_start_and_replay() {
    let mut events = history();
    let first = &mut events[0];
    let RunTransition::Start(start) = &mut first.transition else {
        panic!("the first Event must start the Run");
    };
    start.definition.roles.retain(|role| role.id.0 != "lead");
    assert_eq!(
        Run::start(first.run.clone(), start.as_ref().clone()),
        Err(TransitionError::InvalidFormation),
    );
    assert_eq!(
        Run::replay(&events),
        Err(ReplayError::InvalidEvent {
            index: 0,
            source: TransitionError::InvalidFormation,
        }),
    );
}

#[test]
fn replay_keeps_legacy_closure_after_handover_readable() {
    let task = work(&[]).id;
    let mut events = history();
    events.extend([
        issue("coordinator", &["Read the guide"]),
        report(ReportKind::Result, "old-result"),
        seat("successor", "writer"),
        event(RunTransition::HandoverTask {
            by: member("coordinator"),
            task: task.clone(),
            successor: member("successor"),
        }),
    ]);
    let before_handover = Run::replay(&events[..events.len() - 1]).unwrap();
    assert_eq!(
        before_handover
            .tasks_ready_to_close()
            .map(|work| &work.id)
            .collect::<Vec<_>>(),
        [&task],
    );
    let mut open = Run::replay(&events).unwrap();
    assert_eq!(open.task(&task).unwrap().reports().len(), 1);
    assert!(open.tasks_ready_to_close().next().is_none());
    assert_eq!(
        open.apply(&close("coordinator")),
        Err(TransitionError::ResultRequired)
    );

    events.push(close("coordinator"));
    let closed = Run::replay(&events).unwrap();
    assert!(closed.task(&task).unwrap().is_closed());
}
