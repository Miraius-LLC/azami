pub fn idle_probe_cpu(process: bool) -> u64 {
    use nix::time::{ClockId, clock_gettime};
    let clock = if process { ClockId::CLOCK_PROCESS_CPUTIME_ID } else { ClockId::CLOCK_THREAD_CPUTIME_ID };
    let now = clock_gettime(clock).expect("CPU clock available in the fixture");
    now.tv_sec() as u64 * 1_000_000_000 + now.tv_nsec() as u64
}

pub async fn idle_probe<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
    let span = tracing::trace_span!("idle_loop", probe_loop = name);
    let mut future = std::pin::pin!(work);
    let mut cpu = 0;
    std::future::poll_fn(|cx| {
        let _entered = span.enter();
        let before = idle_probe_cpu(false);
        let result = future.as_mut().poll(cx);
        cpu += idle_probe_cpu(false) - before;
        if result.is_ready() {
            tracing::trace!(target: "idle_cpu", cpu_ns = cpu);
        }
        result
    }).await
}

fn idle_event_row_bytes(row: &EventRow) -> usize {
    let value = |text: &Option<String>| text.as_ref().map_or(0, String::len);
    7 + 17 * 4 + 3 * 8 + usize::from(row.source_at.is_some()) * 8
        + row.event_id.len() + row.run_id.len() + row.event_type.len()
        + row.transition.len() + value(&row.assignment_id) + value(&row.actor_member_id)
        + value(&row.actor_role_id) + value(&row.actor_session_id) + value(&row.node_id)
        + value(&row.command_id) + value(&row.causation_id) + value(&row.actor_kind)
        + value(&row.actor_operator_id)
}

impl Storage {
    pub async fn seed_idle_history(
        &self, run: &RunId, nodes: &[String], total: usize, registrations: usize,
    ) -> Result<String, LedgerError> {
        use azami_formation::{RoleId, SeatingChange};
        use sha2::{Digest, Sha256};
        let existing = self.read_run_events(run).await?;
        let existing_events: Vec<_> = existing.iter().map(|row| row.entry.event.clone()).collect();
        let initial = Run::replay(&existing_events).map_err(|_| LedgerError::InvalidEvent)?;
        let provenance = SeatingActor::Operator {
            operator_id: initial.operator_id().unwrap().into(),
        };
        let lead = MemberId("leader".into());
        let mut history = Vec::new();
        let members = [MemberId("reviewer".into()), MemberId("fixture-member-1".into()), MemberId("fixture-member-2".into())];
        for (index, (member, node)) in members.iter().zip(nodes).enumerate() {
            let pane_id = if index == 0 { "review-pane".into() } else { format!("fixture-pane-{index}") };
            let session_id = if index == 0 {
                r#"["fixture","claude","review-session"]"#.into()
            } else { format!("fixture-session-{index}") };
            let dest = SeatBinding { node_id: node.clone(), pane_id, session_id };
            if index != 0 {
                history.push((None, None, RunTransition::SeatingPlanApplied { entries: 1 }));
                history.push((None, None, RunTransition::ChangeSeat(SeatingChange::Add {
                    role: RoleId(format!("helper-{index}")), member: member.clone(), binding: dest.clone(),
                })));
            }
            for ordinal in 0..registrations {
                let task = TaskId(format!("task:fixture-idle-{index}-{ordinal}"));
                let delivery = DeliveryId(format!("delivery:fixture-idle-{index}-{ordinal}"));
                history.push((None, None, RunTransition::IssueTask { by: lead.clone(), task: Task {
                    id: task.clone(), member: member.clone(), summary: "Synthetic historical Task".into(),
                    touching: vec![], acceptance: vec!["Record fixture evidence".into()],
                }}));
                history.push((Some(delivery.0.clone()), Some(node.clone()), RunTransition::RegisterDelivery {
                    delivery, task: task.clone(), destination: dest.clone(),
                }));
                if ordinal < 4 {
                    history.push((None, None, RunTransition::CancelTask { task: task.clone(), reason: "Synthetic cancellation".into() }));
                    let cancellation = DeliveryId(format!("delivery:fixture-cancel-{index}-{ordinal}"));
                    history.push((Some(cancellation.0.clone()), Some(node.clone()), RunTransition::RegisterCancellationNotice {
                        delivery: cancellation.clone(), task, member: member.clone(), destination: Some(dest.clone()),
                    }));
                    history.push((None, Some(node.clone()), RunTransition::DeferDelivery {
                        delivery: cancellation, generation: None, reason: DeliveryDeferralReason::WorkerCancellationUnsupported,
                    }));
                } else {
                    history.push((None, None, RunTransition::RecordReport {
                        task: task.clone(), report: azami_formation::Report {
                            id: azami_formation::ReportId(format!("report:fixture-result-{index}-{ordinal}")),
                            by: member.clone(), kind: azami_formation::ReportKind::Result,
                        },
                    }));
                    history.push((None, None, RunTransition::CloseTask { by: lead.clone(), task }));
                }
            }
        }
        for name in ["quiet", "progress"] {
            history.push((None, None, RunTransition::IssueTask { by: lead.clone(), task: Task {
                id: TaskId(format!("task:fixture-{name}")), member: lead.clone(),
                summary: "Synthetic active Task".into(), touching: vec![],
                acceptance: vec!["Return fixture evidence".into()],
            }}));
        }
        let mut digest = Sha256::new();
        for index in existing.len() + history.len()..total {
            let transition = RunTransition::RecordReport {
                task: TaskId("task:fixture-progress".into()),
                report: azami_formation::Report {
                    id: azami_formation::ReportId(format!("report:fixture-progress-{index}")),
                    by: lead.clone(),
                    kind: azami_formation::ReportKind::Progress,
                },
            };
            digest.update(v1::encode(&transition).map_err(|_| LedgerError::Write)?.as_bytes());
            history.push((None, None, transition));
        }
        let mut events = existing_events;
        events.extend(history.iter().map(|(_, _, transition)| RunEvent { run: run.clone(), transition: transition.clone() }));
        assert_eq!(events.len(), total);
        Run::replay(&events).expect("seed history must replay before insertion");
        let mut tx = self.begin_ledger_write().await?;
        let mut seating_command = None;
        for (index, (event_id, node_id, transition)) in history.into_iter().enumerate() {
            let event_id = event_id.unwrap_or_else(|| format!("fixture-idle-event-{index}"));
            let command_id = match transition {
                RunTransition::SeatingPlanApplied { .. } => {
                    seating_command = Some(event_id.clone());
                    event_id.clone()
                }
                RunTransition::ChangeSeat(_) => seating_command.take().expect("seating batch header"),
                _ => event_id.clone(),
            };
            let authority = requires_lifecycle_actor(&transition).then_some(&provenance);
            let entry = NewLedgerEvent {
                event_id: event_id.clone(), occurred_at: 1_700_000_000_000 + index as i64,
                source_at: None, actor: LedgerActor::default(), node_id,
                command_id: Some(command_id), causation_id: None,
                event: RunEvent { run: run.clone(), transition },
            };
            append(tx.connection(), &entry, authority, None, None).await?;
        }
        tx.finish(Ok(())).await?;
        assert_eq!(self.read_run_events(run).await?.len(), total);
        Ok(hex::encode(digest.finalize()))
    }
}
