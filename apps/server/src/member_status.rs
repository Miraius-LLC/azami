//! Wire mapping of an already authorized Member overview.

use std::time::{Duration, Instant};

use azami_application::RunLifecycle;
use azami_protocol::azami::v1::{self as wire, ReadRunStatusResponse, RunMemberOverview};
use connectrpc::ConnectError;

pub(crate) fn display_name_budget(deadline: Option<Instant>) -> Duration {
    let cap = Duration::from_millis(25);
    deadline.map_or(cap, |deadline| {
        cap.min(deadline.saturating_duration_since(Instant::now()) / 2)
    })
}

pub(crate) async fn add_worker_display_names(
    lifecycle: &RunLifecycle,
    responses: &mut [ReadRunStatusResponse],
    deadline: Option<Instant>,
) {
    let mut nodes: Vec<_> = responses
        .iter()
        .filter_map(|response| response.member_overview.as_option())
        .flat_map(|overview| &overview.members)
        .filter_map(|member| member.seat.as_option().map(|seat| seat.node_id.clone()))
        .collect();
    if nodes.is_empty() {
        return;
    }
    nodes.sort_unstable();
    nodes.dedup();
    let budget = display_name_budget(deadline);
    if budget.is_zero() {
        return;
    }
    let Ok(Ok(names)) = tokio::time::timeout(budget, lifecycle.worker_display_names(&nodes)).await
    else {
        return;
    };
    for response in responses {
        if let Some(overview) = response.member_overview.as_option_mut() {
            for member in &mut overview.members {
                if let Some(seat) = member.seat.as_option_mut() {
                    seat.node_display_name = names.get(&seat.node_id).cloned();
                }
            }
        }
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use azami_storage::{MigrationMode, Storage};
    use std::sync::Arc;

    #[tokio::test]
    async fn stalled_display_name_lookup_preserves_every_authorized_context() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("names.sqlite");
        let storage = Arc::new(
            Storage::open_ledger(
                &format!("sqlite://{}?mode=rwc", path.display()),
                MigrationMode::Explicit,
            )
            .await
            .unwrap(),
        );
        let origin = "https://server.example";
        let node = "fixture-node".to_owned();
        let second = "fixture-second-node".to_owned();
        for (id, pairing, digest) in [(&node, [91; 32], [92; 32]), (&second, [94; 32], [95; 32])] {
            assert!(
                storage
                    .create_worker_pairing(id, origin, &pairing, Duration::from_secs(60))
                    .await
                    .unwrap()
            );
            storage
                .redeem_worker_pairing(origin, &pairing, &digest)
                .await
                .unwrap();
            storage
                .set_worker_display_name(id, origin, &digest, Some("build-box"))
                .await
                .unwrap();
        }
        for (wrong_origin, wrong_digest) in
            [(origin, [93; 32]), ("https://other.example", [92; 32])]
        {
            storage
                .set_worker_display_name(&node, wrong_origin, &wrong_digest, Some("unrelated"))
                .await
                .unwrap();
        }
        let lifecycle = RunLifecycle::new(Arc::clone(&storage));
        let status = ReadRunStatusResponse {
            member_overview: RunMemberOverview {
                members: vec![wire::RunMemberStatus {
                    seat: wire::MemberStatusSeat {
                        node_id: node.clone(),
                        pane_id: "fixture-pane".into(),
                        ..Default::default()
                    }
                    .into(),
                    ..Default::default()
                }],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let mut contexts = [status.clone(), status.clone()];
        azami_storage::test_fixtures::with_sqlite_fixture_lock(&path, true, async {
            let deadline = Instant::now() + Duration::from_secs(1);
            add_worker_display_names(&lifecycle, &mut contexts, Some(deadline)).await;
            assert!(Instant::now() < deadline);
            assert_eq!(contexts, [status.clone(), status.clone()]);
        })
        .await
        .unwrap();
        let mut contexts = [status];
        add_worker_display_names(&lifecycle, &mut contexts, None).await;
        assert_eq!(
            contexts[0].member_overview.members[0]
                .seat
                .node_display_name
                .as_deref(),
            Some("build-box")
        );
        let both = storage
            .worker_display_names(&[node.clone(), second])
            .await
            .unwrap();
        assert_eq!(both.len(), 2);
        assert!(both.values().all(|name| name == "build-box"));
        storage.revoke_worker_registration(&node).await.unwrap();
        assert!(
            storage
                .worker_display_names(&[node])
                .await
                .unwrap()
                .is_empty()
        );
    }
}
