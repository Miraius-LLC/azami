//! Infer only work currently held by the verified caller, never created work.
use azami_client::ReadRunStatusResponse;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SelectionError {
    #[error("No open Task is assigned to this Member; specify --task.")]
    NoMatch,
    #[error("Several open Tasks are assigned to this Member; specify --task.")]
    Ambiguous,
    #[error("Use the full Task ID from Task history.")]
    FullIdRequired,
}

impl SelectionError {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::NoMatch => "task_selection_no_match",
            Self::Ambiguous => "task_selection_ambiguous",
            Self::FullIdRequired => "task_full_id_required",
        }
    }
}

/// Resolve from the authorized current-state projection, not delivery history.
pub fn held_task(
    status: &ReadRunStatusResponse,
    team: &str,
    member: &str,
) -> Result<String, crate::Failure> {
    use crate::Failure;
    let unsupported = || Failure::MemberConnection(azami_client::ClientError::ProtocolIncompatible);
    if status.run_id != team || status.ended {
        return Err(Failure::MemberConnection(
            azami_client::ClientError::MemberCredentialRejected,
        ));
    }
    let overview = status.member_overview.as_option().ok_or_else(unsupported)?;
    if !matches!(overview.scope.as_str(), "self" | "run") {
        return Err(unsupported());
    }
    let mut rows = overview
        .members
        .iter()
        .filter(|row| row.member_id == member);
    let row = rows.next().ok_or_else(unsupported)?;
    if rows.next().is_some() {
        return Err(unsupported());
    }
    match row.open_tasks.as_slice() {
        [task] if !task.task_id.is_empty() => Ok(task.task_id.clone()),
        [] => Err(Failure::TaskSelection(SelectionError::NoMatch)),
        [_] => Err(unsupported()),
        _ => Err(Failure::TaskSelection(SelectionError::Ambiguous)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_client::{OpenTaskStatus, RunMemberOverview, RunMemberStatus};
    #[test]
    fn only_the_callers_current_open_work_can_be_inferred() {
        let mut status = ReadRunStatusResponse {
            run_id: "run:a".into(),
            member_overview: RunMemberOverview {
                scope: "run".into(),
                members: vec![
                    RunMemberStatus {
                        member_id: "lead".into(),
                        ..Default::default()
                    },
                    RunMemberStatus {
                        member_id: "worker".into(),
                        open_tasks: vec![OpenTaskStatus {
                            task_id: "task:worker".into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        assert!(matches!(
            held_task(&status, "run:a", "lead"),
            Err(crate::Failure::TaskSelection(SelectionError::NoMatch))
        ));
        assert_eq!(
            held_task(&status, "run:a", "worker").unwrap(),
            "task:worker"
        );
        status.member_overview.as_option_mut().unwrap().members[1]
            .open_tasks
            .push(OpenTaskStatus {
                task_id: "task:second".into(),
                ..Default::default()
            });
        assert!(matches!(
            held_task(&status, "run:a", "worker"),
            Err(crate::Failure::TaskSelection(SelectionError::Ambiguous))
        ));
        status.ended = true;
        assert!(held_task(&status, "run:a", "worker").is_err());
        status.ended = false;
        assert!(held_task(&status, "run:other", "worker").is_err());
        status.member_overview = Default::default();
        assert!(matches!(
            held_task(&status, "run:a", "worker"),
            Err(crate::Failure::MemberConnection(
                azami_client::ClientError::ProtocolIncompatible
            ))
        ));
    }
}
