//! Wire mapping of an already authorized Member overview.

use azami_protocol::azami::v1::{self as wire, RunMemberOverview};
use connectrpc::ConnectError;

pub(crate) fn wire_overview(
    overview: azami_application::MemberOverview,
    workers: Option<&crate::workers::WorkerConnections>,
    ended: bool,
) -> Result<RunMemberOverview, ConnectError> {
    let members = overview
        .members
        .into_iter()
        .map(|member| {
            let mut observation = workers.map_or_else(
                || wire::MemberStatusObservation {
                    continuity: "unknown".into(),
                    reason: Some(if ended { "run_ended" } else { "not_observed" }.into()),
                    ..Default::default()
                },
                |workers| workers.member_observation(member.binding.as_ref(), ended),
            );
            observation.delivery_reason = member
                .codex_thread_missing
                .then(|| "codex_thread_missing".into());
            Ok(wire::RunMemberStatus {
                is_coordinator: Some(member.is_coordinator),
                member_id: member.member.0,
                role_id: member.role.0,
                seat: member
                    .binding
                    .map(|binding| wire::MemberStatusSeat {
                        node_id: binding.node_id,
                        pane_id: binding.pane_id,
                        ..Default::default()
                    })
                    .into(),
                open_tasks: member
                    .open_tasks
                    .into_iter()
                    .map(|task| {
                        Ok(wire::OpenTaskStatus {
                            task_id: task.task.0,
                            has_result: task.has_result,
                            latest_report: task.latest_report.map(report).transpose()?.into(),
                            ..Default::default()
                        })
                    })
                    .collect::<Result<_, ConnectError>>()?,
                latest_report: member.latest_report.map(report).transpose()?.into(),
                latest_cancellation: member
                    .latest_cancellation
                    .map(|cancel| {
                        Ok::<_, ConnectError>(wire::StatusCancellation {
                            task_id: cancel.task.0,
                            sequence: sequence(cancel.sequence)?,
                            occurred_at_unix_ms: cancel.occurred_at,
                            ..Default::default()
                        })
                    })
                    .transpose()?
                    .into(),
                observation: Some(observation).into(),
                ..Default::default()
            })
        })
        .collect::<Result<_, ConnectError>>()?;
    Ok(RunMemberOverview {
        scope: overview.scope.into(),
        members,
        ..Default::default()
    })
}

fn sequence(value: i64) -> Result<u64, ConnectError> {
    u64::try_from(value).map_err(|_| ConnectError::internal("Invalid ledger sequence"))
}

fn report(value: azami_application::StatusReport) -> Result<wire::StatusReport, ConnectError> {
    Ok(wire::StatusReport {
        task_id: value.task.0,
        task_state: value.task_state.into(),
        report_id: value.report.id.0,
        member_id: value.report.by.0,
        kind: match value.report.kind {
            azami_formation::ReportKind::Progress => wire::ReportKind::Progress,
            azami_formation::ReportKind::Result => wire::ReportKind::Result,
        }
        .into(),
        sequence: sequence(value.sequence)?,
        occurred_at_unix_ms: value.occurred_at,
        ..Default::default()
    })
}
