//! Member summaries derived from the authorized status snapshot.

use std::collections::HashSet;

use azami_formation::{
    MemberId, Report, ReportKind, RoleId, Run, RunTransition, SeatBinding, TaskId,
};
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
    let own_member = match principal {
        RunPrincipal::Member { member, role, .. } if role != &definition.coordinator => {
            Some(member)
        }
        _ => None,
    };
    if run.is_ended() && matches!(principal, RunPrincipal::Member { .. }) {
        return MemberOverview {
            scope: "none",
            members: Vec::new(),
        };
    }
    let codex_store_deferrals: HashSet<_> = run.codex_store_deferrals().collect();
    let members = run
        .effective_roles()
        .filter_map(|role| {
            let member = run.occupant(&role.id)?;
            if own_member.is_some_and(|own| own != member) {
                return None;
            }
            let visible_report = |event: &LedgerEvent| {
                let RunTransition::RecordReport { task, report } = &event.entry.event.transition
                else {
                    return None;
                };
                let state = run.task(task)?;
                if own_member.is_some_and(|own| own != &state.task().member) {
                    return None;
                }
                Some(StatusReport {
                    task: task.clone(),
                    task_state: if state.cancellation_reason().is_some() {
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
            let open_tasks = events
                .iter()
                .filter_map(|event| {
                    let RunTransition::IssueTask { task, .. } = &event.entry.event.transition
                    else {
                        return None;
                    };
                    let state = run.task(&task.id)?;
                    if state.is_closed() || &state.task().member != member {
                        return None;
                    }
                    Some(OpenTaskStatus {
                        task: task.id.clone(),
                        summary: state.task().summary.clone(),
                        has_result: state
                            .reports()
                            .iter()
                            .any(|report| report.kind == ReportKind::Result),
                        latest_report: events
                            .iter()
                            .rev()
                            .filter_map(visible_report)
                            .find(|report| report.task == task.id),
                    })
                })
                .collect();
            let latest_report = events
                .iter()
                .rev()
                .filter_map(visible_report)
                .find(|report| &report.report.by == member);
            let latest_cancellation = events.iter().rev().find_map(|event| {
                let RunTransition::CancelTask { task, .. } = &event.entry.event.transition else {
                    return None;
                };
                (run.task(task)?.task().member == *member).then(|| StatusCancellation {
                    task: task.clone(),
                    sequence: event.sequence,
                    occurred_at: event.entry.occurred_at,
                })
            });
            Some(MemberStatus {
                is_coordinator: role.id == definition.coordinator,
                member: member.clone(),
                role: role.id.clone(),
                binding: run.seat_binding(member).cloned(),
                codex_thread_missing: codex_store_deferrals.contains(member),
                open_tasks,
                latest_report,
                latest_cancellation,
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
            &RunPrincipal::deployment_operator(),
        );
        assert_eq!(overview.scope, "run");
        assert!(overview.members.is_empty());
    }
}
