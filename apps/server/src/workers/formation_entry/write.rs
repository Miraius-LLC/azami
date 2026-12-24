use super::*;

impl WorkerTransport {
    pub(super) async fn execute_single_use_write(
        &self,
        command: Option<WireCommand>,
        pending: &PreparedEntry,
        token: &str,
        origin: &str,
        digest: &[u8; 32],
        extensions: &axum::http::Extensions,
    ) -> Result<WireResult, ConnectError> {
        let result = match command {
            Some(command) => {
                self.execute_prepared_write(command, pending, token, origin, digest, extensions)
                    .await
            }
            None => Err(EntryError::InvalidScope.rpc_error()),
        };
        self.finish_prepared_attempt(pending, token, result)
    }

    async fn reconcile_prepared_write(
        &self,
        pending: &PreparedEntry,
        admission: MemberWriteAdmission<'_>,
        command: &str,
    ) -> Result<WireResult, ConnectError> {
        let outcome = self
            .storage
            .with_member_command_reconciliation(
                admission.query,
                admission.credential,
                command,
                (pending.request.route == Route::TaskCreate)
                    .then(|| pending.request.targets.first().map(String::as_str))
                    .flatten(),
                |record| {
                    let Some((placement, record)) = record else {
                        return Ok(Err(unknown_command_outcome()));
                    };
                    (admission.consume)(std::slice::from_ref(&placement))?;
                    (admission.confirm_live)()?;
                    Ok(validate_recorded_intent(
                        &pending.request,
                        &placement.seat.run.0,
                        record,
                    ))
                },
            )
            .await
            .map_err(|error| match error {
                LedgerError::SeatBindingChanged => unknown_command_outcome(),
                error => entry_storage_error(error),
            })??;
        (admission.record_outcome)(azami_storage::MemberWriteOutcome::Replayed);
        Ok(outcome)
    }

    pub(super) async fn execute_prepared_write(
        &self,
        command: WireCommand,
        pending: &PreparedEntry,
        token: &str,
        origin: &str,
        digest: &[u8; 32],
        extensions: &axum::http::Extensions,
    ) -> Result<WireResult, ConnectError> {
        use crate::run_commands::{
            cancel_task_with_authority, close_task_with_authority, create_task_with_authority,
            end_run_with_authority, rename_team_with_authority, submit_report_with_authority,
        };

        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::InvalidScope.rpc_error());
        };
        let seat = &placement.seat;
        let principal = RunPrincipal::Member {
            placement_event: (pending.request.route == Route::MemberSeating)
                .then(|| placement.event_id.clone()),
            run: seat.run.clone(),
            member: seat.member.clone(),
            role: seat.role.clone(),
            binding: pending.binding.clone(),
        };
        let correlation = crate::workers::random_identifier()?;
        let owned = pending.is_owned();
        let commit_gate = (owned && pending.request.route != Route::MemberSeating).then(|| {
            self.connections
                .authorization_gate(&pending.binding.node_id)
        });
        let recheck_observation = || self.confirm_entry_live(pending);
        let restricted_tool = owned && !pending.request.cli_owned;
        let owned_task = if restricted_tool {
            let WireCommand::WriteTask(request) = &command else {
                return Err(EntryError::Rejected.rpc_error());
            };
            if request.kind.as_known() != Some(azami_protocol::azami::v1::ReportKind::Result) {
                return Err(EntryError::Rejected.rpc_error());
            }
            Some(azami_formation::TaskId(request.assignment_id.clone()))
        } else {
            None
        };
        let owned_assignee = |run: &azami_formation::Run,
                              member: &azami_formation::MemberId,
                              role: &azami_formation::RoleId| {
            member == &seat.member
                && role != &run.start_facts().definition.coordinator
                && owned_task.as_ref().is_some_and(|task| {
                    run.task(task)
                        .is_some_and(|task| &task.task().member == member)
                })
        };

        let consume = |placements: &[MemberPlacement]| {
            let result = (|| {
                let current = PreparedEntry {
                    placements: placements.to_vec(),
                    ..pending.clone()
                };
                if !pending.request.reconcile_only
                    && matches!(
                        pending.request.route,
                        Route::TaskCreate | Route::TaskClose | Route::TaskCancel
                    )
                    && pending.same_scope(&current)
                {
                    self.confirm_recoverable_observation(&current)?;
                } else {
                    recheck_observation()?;
                }
                self.consume_entry_proof(&current, token)
                    .map_err(|_| LedgerError::SeatBindingChanged)
            })();
            tracing::debug!(request = %correlation, consumed = result.is_ok(), "Formation proof decision");
            result
        };
        let confirm_live = || recheck_observation().map(|_| ());
        let record_outcome = |outcome| {
            tracing::debug!(request = %correlation, ?outcome, "Formation write outcome");
        };
        let team = pending
            .request
            .team
            .as_ref()
            .map(|team| RunId(team.clone()));
        let admission = MemberWriteAdmission {
            query: MemberEntryQuery {
                binding: &pending.binding,
                team_name: None,
                authorize: restricted_tool
                    .then_some(MemberEntryAuthorization::Require(&owned_assignee)),
                team: team.as_ref(),
                allow_ended_coordinator: false,
                infer_task: false,
            },
            credential: (origin, digest),
            consume: &consume,
            confirm_live: &confirm_live,
            commit_gate,
            record_outcome: &record_outcome,
        };

        match command {
            WireCommand::ApplySeating(mut request) => {
                let intent = request
                    .seating_intent
                    .as_deref()
                    .ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    None,
                    Intent::MemberSeating(intent),
                )?;
                if request.formation_notice_language.is_some() {
                    return Err(EntryError::InvalidScope.rpc_error());
                }
                request.seating_intent =
                    Some(crate::run_commands::canonical_member_seating_intent(
                        intent,
                        &seat.run,
                        &seat.member,
                    )?);
                let response = crate::run_commands::apply_seating_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    self.formation_notice_renderer,
                    &principal,
                    *request,
                    Some(self),
                    Some(admission),
                    confirm_live,
                )
                .await?;
                Ok(WireResult::AppliedSeating(Box::new(response.body)))
            }
            WireCommand::RebindMember(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    Some(&request.member_id),
                    Intent::MemberRebind {
                        member: &request.member_id,
                        target: &request.target,
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let result = self
                    .execute_rebind(
                        *request,
                        azami_storage::RebindAuthority::Coordinator {
                            placement,
                            admission: Some(admission),
                        },
                    )
                    .await?;
                Ok(WireResult::MemberRebound(Box::new(result)))
            }
            WireCommand::RestartMember(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    Some(&request.member_id),
                    Intent::MemberRestart {
                        member: &request.member_id,
                        fresh: request.fresh,
                    },
                )?;
                let response = self
                    .request_managed_restart(
                        pending,
                        placement,
                        token,
                        admission.commit_gate.as_ref(),
                        *request,
                    )
                    .await?;
                Ok(WireResult::ManagedRestart(Box::new(response)))
            }
            WireCommand::RenameTeam(request) => {
                pending.check_write(
                    &request.team_id,
                    &request.command_id,
                    None,
                    Intent::TeamRename {
                        name: &request.name,
                    },
                )?;
                let response = rename_team_with_authority(
                    &self.lifecycle,
                    &principal,
                    *request,
                    || Ok(()),
                    Some((&placement.event_id, admission)),
                )
                .await?;
                Ok(WireResult::RenamedTeam(Box::new(response.body)))
            }
            WireCommand::CloseTeam(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    None,
                    Intent::TeamClose,
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = end_run_with_authority(
                    &self.lifecycle,
                    &principal,
                    *request,
                    Some(admission),
                    Some(self),
                )
                .await?;
                Ok(WireResult::ClosedTeam(Box::new(response.body)))
            }
            WireCommand::CloseTask(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskClose {
                        task: &request.assignment_id,
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = close_task_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    principal,
                    *request,
                    Some(admission),
                )
                .await?;
                Ok(WireResult::ClosedTask(Box::new(response.body)))
            }
            WireCommand::CancelTask(request) => {
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskCancel {
                        task: &request.assignment_id,
                        reason: &request.reason,
                    },
                )?;
                if request.team_name.is_some() {
                    return Err(EntryError::InvalidScope.rpc_error());
                }
                let response = cancel_task_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    principal,
                    *request,
                    Some(admission),
                )
                .await?;
                Ok(WireResult::CanceledTask(Box::new(response.body)))
            }
            WireCommand::CreateTask(request) => {
                let lookup = pending.request.reconcile_only && pending.request.targets.is_empty();
                let intent = if lookup {
                    if !request.member_id.is_empty()
                        || !request.summary.is_empty()
                        || !request.editable_paths.is_empty()
                        || !request.acceptance_criteria.is_empty()
                    {
                        return Err(EntryError::InvalidScope.rpc_error());
                    }
                    Intent::TaskCreateLookup
                } else {
                    Intent::TaskCreate {
                        recipient: &request.member_id,
                        summary: &request.summary,
                        editable_paths: &request.editable_paths,
                        acceptance: &request.acceptance_criteria,
                    }
                };
                pending.check_write(
                    &request.run_id,
                    &request.command_id,
                    (!lookup).then_some(request.member_id.as_str()),
                    intent,
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = create_task_with_authority(
                    &self.lifecycle,
                    &self.connections,
                    principal,
                    *request,
                    Some(admission),
                    Some(self),
                )
                .await?;
                Ok(WireResult::CreatedTask(Box::new(response.body)))
            }
            WireCommand::WriteTask(request) => {
                let kind = request
                    .kind
                    .as_known()
                    .ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
                pending.check_write(
                    &seat.run.0,
                    &request.command_id,
                    Some(&request.assignment_id),
                    Intent::TaskWrite {
                        task: Some(&request.assignment_id),
                        kind,
                        body: request.body.as_bytes(),
                    },
                )?;
                if pending.request.reconcile_only {
                    return self
                        .reconcile_prepared_write(pending, admission, &request.command_id)
                        .await;
                }
                let response = submit_report_with_authority(
                    &self.lifecycle,
                    principal,
                    *request,
                    Some(admission),
                    &self.connections,
                    extensions,
                )
                .await?;
                Ok(WireResult::WrittenTask(Box::new(response.body)))
            }
            _ => Err(EntryError::InvalidScope.rpc_error()),
        }
    }
}
