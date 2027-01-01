//! Member summaries derived from the authorized status snapshot.

use std::collections::{HashMap, HashSet};

use azami_formation::{MemberId, Report, RoleId, Run, RunTransition, SeatBinding, TaskId};
use azami_storage::{HistoryEvents, LedgerEvent};

use crate::RunPrincipal;

#[derive(Debug, PartialEq, Eq)]
pub struct MemberOverview {
    pub scope: &'static str,
    pub members: Vec<MemberStatus>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MemberStatus {
    pub is_coordinator: bool,
    pub member: MemberId,
    pub role: RoleId,
    pub binding: Option<SeatBinding>,
    pub codex_thread_missing: bool,
    pub open_tasks: Vec<OpenTaskStatus>,
    pub latest_report: Option<StatusReport>,
    pub latest_cancellation: Option<StatusCancellation>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct OpenTaskStatus {
    pub task: TaskId,
    pub summary: String,
    pub has_result: bool,
    pub latest_report: Option<StatusReport>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusReport {
    pub task: TaskId,
    pub task_state: &'static str,
    pub report: Report,
    pub sequence: i64,
    pub occurred_at: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct StatusCancellation {
    pub task: TaskId,
    pub sequence: i64,
    pub occurred_at: i64,
}

pub(crate) fn member_overview(
    run: &Run,
    events: HistoryEvents<'_>,
    principal: &RunPrincipal,
) -> MemberOverview {
    let definition = &run.start_facts().definition;
    let own_member = (principal.role != definition.coordinator).then_some(&principal.member);
    if run.is_ended() {
        return MemberOverview {
            scope: "none",
            members: Vec::new(),
        };
    }
    let mut tasks_by_member = HashMap::<_, Vec<_>>::new();
    let mut reports_by_task = HashMap::new();
    let mut reports_by_author = HashMap::new();
    let mut cancellations = HashMap::new();
    for event in events.iter() {
        match &event.entry.event.transition {
            RunTransition::IssueTask { task, .. } => {
                if let Some(state) = run.task(&task.id)
                    && !state.is_closed()
                {
                    tasks_by_member
                        .entry(&state.task().member)
                        .or_default()
                        .push(state);
                }
            }
            RunTransition::RecordReport { task, report } => {
                if let Some(state) = run.task(task)
                    && own_member.is_none_or(|own| own == &state.task().member)
                {
                    reports_by_task.insert(task, event);
                    reports_by_author.insert(&report.by, event);
                }
            }
            RunTransition::CancelTask { task, .. } => {
                if let Some(state) = run.task(task) {
                    cancellations.insert(
                        &state.task().member,
                        StatusCancellation {
                            task: task.clone(),
                            sequence: event.sequence,
                            occurred_at: event.entry.occurred_at,
                        },
                    );
                }
            }
            _ => {}
        }
    }
    let report_status = |event: &LedgerEvent| {
        let RunTransition::RecordReport { task, report } = &event.entry.event.transition else {
            return None;
        };
        let state = run.task(task)?;
        Some(StatusReport {
            task: task.clone(),
            task_state: if state.is_canceled() {
                "canceled"
            } else if state.is_closed() {
                "closed"
            } else {
                "open"
            },
            report: report.clone(),
            sequence: event.sequence,
            occurred_at: event.entry.occurred_at,
        })
    };
    let codex_store_deferrals: HashSet<_> = run.codex_store_deferrals().collect();
    let members = run
        .effective_roles()
        .filter_map(|role| {
            let member = run.occupant(&role.id)?;
            if own_member.is_some_and(|own| own != member) {
                return None;
            }
            let open_tasks = tasks_by_member
                .remove(member)
                .into_iter()
                .flatten()
                .map(|state| OpenTaskStatus {
                    task: state.task().id.clone(),
                    summary: state.task().summary.clone(),
                    has_result: state.has_current_result(),
                    latest_report: reports_by_task
                        .get(&state.task().id)
                        .copied()
                        .and_then(report_status),
                })
                .collect();
            Some(MemberStatus {
                is_coordinator: role.id == definition.coordinator,
                member: member.clone(),
                role: role.id.clone(),
                binding: run.seat_binding(member).cloned(),
                codex_thread_missing: codex_store_deferrals.contains(member),
                open_tasks,
                latest_report: reports_by_author
                    .get(member)
                    .copied()
                    .and_then(report_status),
                latest_cancellation: cancellations.remove(member),
            })
        })
        .collect();
    MemberOverview {
        scope: if own_member.is_some() { "self" } else { "run" },
        members,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_formation::{FormationDefinition, RunEvent, RunId, RunStart};

    #[tokio::test]
    async fn member_overview_preserves_task_order_and_latest_reports_in_a_retained_history() {
        use azami_formation::{ReportId, ReportKind, Task};
        use azami_storage::{
            MigrationMode, NewLedgerEvent, Storage,
            test_fixtures::{SqliteFixture, close_pool, seed_unkeyed_event},
        };
        use std::time::{Duration, Instant};

        let measure = std::env::var_os("AZAMI_MEASURE_MEMBER_OVERVIEW").is_some();
        let report_count = if measure { 12_000 } else { 12 };
        let task_count = if measure { 80 } else { 4 };
        let fixture = SqliteFixture::new().await.unwrap();
        let storage = Storage::open_ledger(fixture.url(), MigrationMode::Explicit)
            .await
            .unwrap();
        let reader = storage.register_ledger_reader().await.unwrap();
        let run_id = RunId("run:overview-fixture".into());
        let lead = MemberId("lead-member".into());
        let writer = MemberId("writer-member".into());
        let definition = FormationDefinition::from_toml(
            "version=1\nid='team'\ncoordinator='lead'\n[[roles]]\nid='lead'\n[[roles]]\nid='writer'\n",
        )
        .unwrap();
        let mut transitions = vec![
            RunTransition::Start(Box::new(RunStart {
                definition,
                definition_digest: "digest".into(),
                azami_version: "0.0.3".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            })),
            RunTransition::SeatMember {
                member: lead.clone(),
                role: RoleId("lead".into()),
            },
            RunTransition::SeatMember {
                member: writer.clone(),
                role: RoleId("writer".into()),
            },
        ];
        transitions.extend((0..task_count).map(|index| RunTransition::IssueTask {
            by: lead.clone(),
            task: Task {
                id: TaskId(format!("task:{index}")),
                member: writer.clone(),
                summary: format!("Work {index}"),
                touching: Vec::new(),
                acceptance: Vec::new(),
            },
        }));
        transitions.extend((0..report_count).map(|index| RunTransition::RecordReport {
            task: TaskId("task:0".into()),
            report: Report {
                by: writer.clone(),
                id: ReportId(format!("progress-{index}")),
                kind: ReportKind::Progress,
            },
        }));
        for (index, transition) in transitions.into_iter().enumerate() {
            seed_unkeyed_event(
                &storage,
                &NewLedgerEvent {
                    event_id: format!("event-{index}"),
                    occurred_at: i64::try_from(index).unwrap(),
                    source_at: None,
                    actor: Default::default(),
                    node_id: None,
                    command_id: None,
                    causation_id: None,
                    event: RunEvent {
                        run: run_id.clone(),
                        transition,
                    },
                },
            )
            .await
            .unwrap();
        }
        let rows = storage.read_run_events(&run_id).await.unwrap();
        let run = Run::replay(
            &rows
                .iter()
                .map(|row| row.entry.event.clone())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let principal = RunPrincipal {
            run: run_id.clone(),
            member: MemberId("lead".into()),
            role: RoleId("lead".into()),
            binding: SeatBinding {
                window_id: None,
                node_id: "node".into(),
                pane_id: "lead".into(),
                session_id: "lead-session".into(),
            },
            placement_event: None,
        };
        let mut slow = 0;
        for sample in 1..=if measure { 7 } else { 1 } {
            let start = Instant::now();
            let overview = member_overview(&run, HistoryEvents::from_slice(&rows), &principal);
            let elapsed = start.elapsed();
            let member = overview
                .members
                .iter()
                .find(|member| member.member == writer)
                .unwrap();
            assert_eq!(member.open_tasks.len(), task_count);
            for (index, task) in member.open_tasks.iter().enumerate() {
                assert_eq!(task.task.0, format!("task:{index}"));
                assert_eq!(task.latest_report.is_some(), index == 0);
            }
            let latest = member.latest_report.as_ref().unwrap();
            assert_eq!(latest.report.id.0, format!("progress-{}", report_count - 1));
            assert_eq!(member.open_tasks[0].latest_report.as_ref(), Some(latest));
            if measure {
                println!(
                    "sample={sample} events={} tasks={task_count} elapsed_us={}",
                    rows.len(),
                    elapsed.as_micros()
                );
                slow += usize::from(elapsed >= Duration::from_millis(50));
            }
        }
        drop(reader);
        close_pool(&storage).await;
        fixture.close().unwrap();
        assert_eq!(
            slow, 0,
            "retained overview exceeded the 50 ms fixture budget"
        );
    }

    #[test]
    fn an_empty_projection_is_distinct_from_unsupported() {
        let run = Run::replay(&[RunEvent {
            run: RunId("empty".into()),
            transition: RunTransition::Start(Box::new(RunStart {
                definition: FormationDefinition::from_toml(
                    "version=1\nid='team'\ncoordinator='lead'\n[[roles]]\nid='lead'\n",
                )
                .unwrap(),
                definition_digest: "digest".into(),
                azami_version: "0.0.2".into(),
                policy_version: "1".into(),
                enrolled_create: None,
            })),
        }])
        .unwrap();
        let overview = member_overview(
            &run,
            HistoryEvents::from_slice(&[]),
            &RunPrincipal {
                run: RunId("empty".into()),
                member: MemberId("lead".into()),
                role: RoleId("lead".into()),
                binding: SeatBinding {
                    window_id: None,
                    node_id: "node".into(),
                    pane_id: "lead".into(),
                    session_id: "lead-session".into(),
                },
                placement_event: None,
            },
        );
        assert_eq!(overview.scope, "run");
        assert!(overview.members.is_empty());
    }
}
