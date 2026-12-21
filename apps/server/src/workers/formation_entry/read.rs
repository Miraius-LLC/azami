use super::*;

impl WorkerTransport {
    async fn consume_prepared_read(
        &self,
        pending: &PreparedEntry,
        token: &str,
    ) -> Result<(), ConnectError> {
        let team = pending
            .request
            .team
            .as_ref()
            .map(|team| RunId(team.clone()));
        let check_operation_authority = matches!(
            pending.request.route,
            Route::TaskRead | Route::TaskWait | Route::TaskWaitOpen | Route::MemberRebindPreview
        );
        let unseated_rebind_target = AtomicBool::new(false);
        let result = self
            .storage
            .with_member_entry_authority(
                MemberEntryQuery {
                    binding: &pending.binding,
                    team_name: None,
                    authorize: None,
                    team: team.as_ref(),
                    allow_ended_coordinator: pending.request.route == Route::TeamShow,
                    infer_task: false,
                },
                (&pending.origin, &pending.worker_digest),
                placement_access(pending.request.route),
                false,
                |run, placement| {
                    // Prepare has already resolved any short references in this scope.
                    let authorized = !check_operation_authority
                        || operation_authorized(
                            &pending.request,
                            run,
                            placement,
                            &pending.binding,
                            None,
                        );
                    if authorized && rebind_target_unseated(&pending.request, run) {
                        unseated_rebind_target.store(true, Ordering::Relaxed);
                    }
                    authorized
                },
                |placements, _, authorized| {
                    let current = PreparedEntry {
                        placements,
                        ..pending.clone()
                    };
                    if unseated_rebind_target.load(Ordering::Relaxed) {
                        self.consume_entry_proof(&current, token)
                            .map_err(|_| LedgerError::SeatBindingChanged)?;
                        self.formation_observation(&current.binding)
                            .map_err(|_| LedgerError::SeatBindingChanged)?;
                        Err(LedgerError::TargetSessionIneligible)
                    } else if authorized {
                        self.consume_read_proof(&current, token)
                    } else {
                        // Preserve the read path's specific denial after proof validation.
                        self.confirm_entry_live(&current)?;
                        self.consume_entry_proof(&current, token)
                            .map_err(|_| LedgerError::SeatBindingChanged)
                    }
                },
            )
            .await
            .map_err(|error| match error {
                LedgerError::WorkerCredentialRejected
                | LedgerError::SeatBindingChanged
                | LedgerError::Read
                | LedgerError::InvalidEvent
                | LedgerError::UnsupportedSchemaVersion(_) => EntryError::Rejected.rpc_error(),
                LedgerError::MemberObservationUnavailable => prepared_observation_error(error),
                LedgerError::TargetSessionIneligible => crate::workers::rebind::rebind_error(error),
                _ => crate::workers::registry_unavailable(),
            });
        self.finish_prepared_attempt(pending, token, result)
    }

    fn consume_read_proof(&self, current: &PreparedEntry, token: &str) -> Result<(), LedgerError> {
        // Reject an invalid proof or changed seat before reporting a transient gap.
        self.consume_entry_proof(current, token)
            .map_err(|_| LedgerError::SeatBindingChanged)?;
        self.confirm_recoverable_observation(current)
    }

    async fn prepared_team_directory(
        &self,
        pending: &PreparedEntry,
        token: &str,
        request: &azami_protocol::azami::v1::ListActiveTeamsRequest,
    ) -> Result<azami_protocol::azami::v1::ListActiveTeamsResponse, ConnectError> {
        use crate::formation_reads::{read_error, team_directory_limit, team_directory_response};
        use azami_application::{LoadRunError, ReadRunError};

        let limit = self.finish_prepared_attempt(pending, token, team_directory_limit(request))?;
        let placement = pending
            .placements
            .first()
            .ok_or_else(member_selection_no_match)?;
        let teams = self
            .storage
            .read_member_directory_snapshot(
                &pending.binding,
                (&pending.origin, &pending.worker_digest),
                |placements| {
                    self.consume_entry_proof(
                        &PreparedEntry {
                            placements,
                            ..pending.clone()
                        },
                        token,
                    )
                    .map_err(|_| LedgerError::SeatBindingChanged)
                },
            )
            .await
            .map_err(|error| read_error(ReadRunError::Load(LoadRunError::from(error))));
        let teams = self.finish_prepared_attempt(pending, token, teams)?;
        let directory = azami_application::authorize_team_directory(
            &teams,
            &prepared_principal(pending, placement),
            request.machine_id.as_deref(),
        )
        .map_err(|error| read_error(ReadRunError::Load(LoadRunError::from(error))))?;
        self.confirm_recoverable_observation(pending)
            .map_err(prepared_observation_error)?;
        team_directory_response(directory, request, limit)
    }

    pub(super) async fn execute_prepared_read(
        &self,
        command: WireCommand,
        pending: PreparedEntry,
        token: &str,
    ) -> Result<Response<ExecuteFormationEntryResponse>, ConnectError> {
        use crate::formation_reads::{
            read_inbox_with_entry, read_status_with_entry, report_page_position,
        };

        let route = pending.request.route;
        let live = || self.confirm_recoverable_observation(&pending);
        // Implicit selection must still compare the complete set of seated Teams.
        let single_team = pending.request.team.is_some() && pending.placements.len() == 1;
        let consume = || self.consume_read_proof(&pending, token);
        let view_scope = |placement| {
            let mut scope = read_scope(
                &pending,
                placement,
                if single_team { &consume } else { &live },
            );
            scope.proof_access =
                (single_team && !pending.is_owned()).then(|| placement_access(route));
            scope
        };
        let result = match command {
            WireCommand::PreviewMemberRebind(request) if route == Route::MemberRebindPreview => {
                let [placement] = pending.placements.as_slice() else {
                    return Err(EntryError::InvalidScope.rpc_error());
                };
                pending.check_payload(Intent::MemberRebindPreview {
                    member: &request.member_id,
                })?;
                if placement.seat.run.0 != request.team_id
                    || pending.request.targets.as_slice() != [request.member_id.as_str()]
                {
                    return Err(EntryError::Rejected.rpc_error());
                }
                self.consume_prepared_read(&pending, token).await?;
                let result = self
                    .preview_rebind(
                        &placement.seat.run,
                        &azami_storage::RebindAuthority::Coordinator {
                            placement,
                            admission: None,
                        },
                        request.member_id,
                    )
                    .await
                    .map_err(crate::workers::rebind::rebind_error)?;
                self.confirm_entry_live(&pending)
                    .map_err(crate::workers::rebind::rebind_error)?;
                WireResult::MemberRebindPreview(Box::new(result))
            }
            WireCommand::ReadTask(request) if route == Route::TaskRead => {
                let after = report_page_position(&request.page_token)?;
                pending.check_payload(Intent::TaskRead {
                    task: Some(&request.assignment_id),
                    after,
                    page_size: request.page_size,
                    latest: request.latest,
                })?;
                if pending.request.targets.as_slice() != [request.assignment_id.as_str()] {
                    return Err(EntryError::Rejected.rpc_error());
                }
                self.consume_prepared_read(&pending, token).await?;
                WireResult::TaskReports(Box::new(
                    self.prepared_report_page(&pending, *request).await?,
                ))
            }
            WireCommand::ListTasks(request) if route == Route::TaskList => {
                pending.check_payload(Intent::TaskList {
                    cursor: request.cursor.as_deref(),
                    open_only: request.open_only,
                })?;
                if (request.cursor.is_some() && request.run_id.is_empty())
                    || !request.member_id.is_empty()
                    || pending.request.team.as_deref().unwrap_or_default() != request.run_id
                {
                    return Err(EntryError::Rejected.rpc_error());
                }
                if !single_team {
                    self.consume_prepared_read(&pending, token).await?;
                }
                let mut contexts = Vec::with_capacity(pending.placements.len());
                for placement in &pending.placements {
                    let request = azami_protocol::azami::v1::ReadInboxRequest {
                        run_id: placement.seat.run.0.clone(),
                        member_id: placement.seat.member.0.clone(),
                        after_sequence: request.after_sequence,
                        cursor: request.cursor.clone(),
                        open_only: request.open_only,
                        ..Default::default()
                    };
                    let response = read_inbox_with_entry(
                        &self.lifecycle,
                        &self.connections,
                        &prepared_principal(&pending, placement),
                        request,
                        Some(view_scope(placement)),
                    )
                    .await;
                    let mut inbox = self
                        .finish_prepared_attempt(&pending, token, response)?
                        .body;
                    if pending.is_owned() && !pending.request.cli_owned {
                        inbox
                            .entries
                            .retain(|entry| entry.assignee_member_id == placement.seat.member.0);
                    }
                    contexts.push(inbox);
                }
                live().map_err(prepared_observation_error)?;
                WireResult::TaskList(Box::new(azami_protocol::azami::v1::FormationEntryInboxes {
                    contexts,
                    ..Default::default()
                }))
            }
            WireCommand::ListTeams(request) if route == Route::TeamList => {
                pending.check_payload(Intent::TeamList(&request))?;
                WireResult::Teams(Box::new(
                    self.prepared_team_directory(&pending, token, &request)
                        .await?,
                ))
            }
            WireCommand::ListPanes(_) if route == Route::PaneList => {
                pending.check_payload(Intent::PaneList)?;
                self.consume_prepared_read(&pending, token).await?;
                let panes = crate::run_commands::member_pane_inventory(&self.connections);
                live().map_err(prepared_observation_error)?;
                WireResult::Panes(Box::new(panes))
            }
            WireCommand::Show(request)
                if matches!(
                    route,
                    Route::TeamShow | Route::MemberShow | Route::MemberList
                ) =>
            {
                if route == Route::MemberList {
                    pending.check_payload(Intent::MemberList)?;
                    if request.message_recipients_only != pending.request.team.is_some() {
                        return Err(EntryError::Rejected.rpc_error());
                    }
                }
                if pending.request.team.as_deref().unwrap_or_default() != request.run_id {
                    return Err(EntryError::Rejected.rpc_error());
                }
                if !single_team {
                    self.consume_prepared_read(&pending, token).await?;
                }
                let mut contexts = Vec::with_capacity(pending.placements.len());
                for placement in &pending.placements {
                    let mut request = (*request).clone();
                    request.run_id.clone_from(&placement.seat.run.0);
                    let response = read_status_with_entry(
                        &self.lifecycle,
                        &self.connections,
                        &prepared_principal(&pending, placement),
                        request,
                        Some(view_scope(placement)),
                    )
                    .await;
                    let response = self.finish_prepared_attempt(&pending, token, response)?;
                    contexts.push(response.body);
                }
                crate::member_status::add_worker_display_names(&self.lifecycle, &mut contexts)
                    .await;
                live().map_err(prepared_observation_error)?;
                WireResult::Statuses(Box::new(FormationEntryStatuses {
                    contexts,
                    ..Default::default()
                }))
            }
            command
                if matches!(
                    (&command, route),
                    (
                        WireCommand::OpenReportReader(_),
                        Route::TaskWait | Route::TaskWaitOpen
                    ) | (WireCommand::ReadOpenWait(_), Route::TaskWaitOpen)
                ) =>
            {
                self.consume_prepared_read(&pending, token).await?;
                let result = match command {
                    WireCommand::ReadOpenWait(request) => {
                        let snapshot = self.open_wait_snapshot(&pending, &request).await?;
                        if snapshot.report.as_option().is_some() {
                            return Response::ok(ExecuteFormationEntryResponse {
                                result: Some(WireResult::OpenWait(Box::new(snapshot))),
                                ..Default::default()
                            });
                        }
                        WireResult::OpenWait(Box::new(snapshot))
                    }

                    _ => WireResult::ReportReader(Box::default()),
                };
                let lifetime = self.lifetimes.member_credential();
                let reader = self
                    .formation_preparations
                    .lock()
                    .expect("Formation preparation mutex")
                    .open_reader(pending, Instant::now(), lifetime)
                    .map_err(EntryError::rpc_error)?;
                let mut header = HeaderValue::from_str(reader.expose_secret())
                    .map_err(|_| EntryError::Unavailable.rpc_error())?;
                header.set_sensitive(true);
                return Ok(Response::new(ExecuteFormationEntryResponse {
                    result: Some(result),
                    ..Default::default()
                })
                .with_header(azami_protocol::FORMATION_REPORT_READER_HEADER, header)
                .with_header(
                    azami_protocol::FORMATION_REPORT_READER_TTL_HEADER,
                    lifetime.as_millis().to_string(),
                )
                .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store")));
            }
            _ => return Err(EntryError::Rejected.rpc_error()),
        };
        let gate = pending.is_owned().then(|| {
            self.connections
                .authorization_gate(&pending.binding.node_id)
        });
        let _guard = match &gate {
            Some(gate) => {
                #[cfg(test)]
                if let WireResult::TaskList(inboxes) = &result {
                    let pause = self.before_owned_task_list_release.lock().unwrap().take();
                    if let Some((buffered, resume)) = pause {
                        buffered.send(inboxes.as_ref().clone()).unwrap();
                        resume.await.unwrap();
                    }
                }
                let guard = gate.lock().await;
                self.confirm_entry_live(&pending)
                    .map_err(prepared_observation_error)?;
                Some(guard)
            }
            None => None,
        };
        Ok(Response::new(ExecuteFormationEntryResponse {
            result: Some(result),
            ..Default::default()
        }))
    }

    pub(super) async fn wait_reader(
        &self,
        reader: &str,
        origin: &str,
        digest: &[u8; 32],
    ) -> Result<PreparedEntry, ConnectError> {
        let pending = self
            .formation_preparations
            .lock()
            .expect("Formation preparation mutex")
            .reader(reader, Instant::now())
            .filter(|pending| pending.origin == origin && &pending.worker_digest == digest);
        match pending {
            Some(pending) => Ok(pending),
            None => Err(self.reject_formation_proof(origin, digest).await),
        }
    }

    pub(super) async fn read_held_wait(
        &self,
        reader: &str,
        digest: &[u8; 32],
        pending: PreparedEntry,
        command: &WireCommand,
    ) -> Result<WireResult, ConnectError> {
        use azami_protocol::azami::v1::wait_report_visit_result::Outcome;
        let hold = match command {
            WireCommand::ReadOpenWait(request) => request.hold_ms,
            WireCommand::ReadWaitBatch(batch)
                if batch.visits.len() == pending.request.targets.len() =>
            {
                batch.hold_ms
            }
            _ => 0,
        };
        let (mut result, held) = self.hold_report_read(
            reader, digest, pending, hold,
            |task| match command {
                WireCommand::ReadWaitBatch(batch) => batch.visits.iter().any(|visit| visit.task_id == task),
                _ => true,
            },
            |pending| async move {
                match command {
                    WireCommand::ReadOpenWait(request) => {
                        let snapshot = self.open_wait_snapshot(&pending, request).await?;
                        let idle = snapshot.report.as_option().is_none();
                        Ok((WireResult::OpenWait(Box::new(snapshot)), idle))
                    }
                    WireCommand::ReadWaitBatch(request) => {
                        let batch = self.prepared_wait_batch(&pending, request).await?;
                        let idle = batch.visits.len() == request.visits.len() && batch.visits.iter().all(|visit| {
                            matches!(&visit.outcome, Some(Outcome::Page(page)) if page.reports.is_empty() && page.next_page_token.is_empty())
                        });
                        Ok((WireResult::WaitBatch(Box::new(batch)), idle))
                    }
                    _ => unreachable!("held wait command"),
                }
            },
        ).await?;
        match &mut result {
            WireResult::OpenWait(reply) => reply.held = held,
            WireResult::WaitBatch(reply) => reply.held = held,
            _ => unreachable!("held wait response"),
        }
        Ok(result)
    }

    async fn open_wait_snapshot(
        &self,
        pending: &PreparedEntry,
        request: &azami_protocol::azami::v1::ReadOpenTaskWait,
    ) -> Result<azami_protocol::azami::v1::OpenTaskWait, ConnectError> {
        if pending.request.route != Route::TaskWaitOpen
            || request.after < 0
            || request.checkpoint.is_set() && request.after != 0
        {
            return Err(EntryError::InvalidScope.rpc_error());
        }
        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        let live = || self.confirm_recoverable_observation(pending);
        let snapshot = self
            .lifecycle
            .read_open_task_wait(
                &prepared_principal(pending, placement),
                &placement.seat.run,
                request.after,
                request.progress,
                request
                    .checkpoint
                    .as_option()
                    .map(|position| (position.sequence, position.history_proof.as_slice())),
                read_scope(pending, placement, &live),
            )
            .await
            .map_err(crate::formation_reads::read_error)?;
        live().map_err(prepared_observation_error)?;
        let mut response = azami_protocol::azami::v1::OpenTaskWait {
            has_open_tasks: snapshot.has_open_tasks,
            history_proof: snapshot
                .history_proof
                .map_or_else(Vec::new, |proof| proof.to_vec()),
            ..Default::default()
        };
        if let Some((task, entry, predecessor)) = snapshot.matched {
            response.report = crate::formation_reads::wire_report(&task, entry)?.into();
            response.previous_sequence = predecessor.unsigned_abs();
        }
        Ok(response)
    }

    pub(super) async fn hold_report_read<T, F>(
        &self,
        reader: &str,
        digest: &[u8; 32],
        pending: PreparedEntry,
        hold_ms: u32,
        relevant: impl Fn(&str) -> bool,
        read: impl Fn(PreparedEntry) -> F,
    ) -> Result<(T, bool), ConnectError>
    where
        F: std::future::Future<Output = Result<(T, bool), ConnectError>> + Send,
    {
        let hold_ms = hold_ms.min(azami_protocol::formation_entry::WAIT_HOLD_MS);
        let Some(_slot) = (hold_ms != 0)
            .then(|| self.connections.report_wait_slots.try_acquire().ok())
            .flatten()
        else {
            return read(pending).await.map(|(result, _)| (result, false));
        };
        let team = pending
            .placements
            .first()
            .map_or("", |placement| placement.seat.run.0.as_str());
        let mut commits = self.connections.subscribe_reports(team);
        let until = tokio::time::Instant::now() + std::time::Duration::from_millis(hold_ms.into());
        let origin = pending.origin.clone();
        let mut phase = self.server_phase.clone();
        let quiescing = async {
            if let Some(phase) = &mut phase {
                let _ = phase
                    .wait_for(|phase| *phase != crate::ServerPhase::Ready)
                    .await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let hold_read = async {
            let (mut result, mut idle) = read(pending).await?;
            while idle {
                let recheck = async {
                    while let Ok(task) = commits.recv().await {
                        if relevant(&task) {
                            break;
                        }
                    }
                    let pending = self.wait_reader(reader, &origin, digest).await?;
                    read(pending).await
                };
                match tokio::time::timeout_at(until, recheck).await {
                    Ok(next) => (result, idle) = next?,
                    Err(_) => break,
                }
            }
            Ok((result, true))
        };
        tokio::select! {
            biased;
            () = quiescing => Err(ConnectError::unavailable("Server is quiescing")),
            result = hold_read => result,
        }
    }

    async fn prepared_wait_batch(
        &self,
        pending: &PreparedEntry,
        request: &azami_protocol::azami::v1::ReadWaitReportBatch,
    ) -> Result<azami_protocol::azami::v1::WaitReportBatch, ConnectError> {
        use azami_application::WaitReportItemError;
        use azami_formation::TaskId;
        use azami_protocol::{
            azami::v1::{
                WaitReportBatch, WaitReportRejection, WaitReportVisitResult,
                wait_report_visit_result::Outcome,
            },
            formation_entry::{WAIT_BATCH_RESPONSE_BYTES, WAIT_BATCH_SIZE, wait_visit_size},
        };

        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        if pending.request.route != Route::TaskWait
            || request.team_id != placement.seat.run.0
            || request.visits.is_empty()
            || request.visits.len() > WAIT_BATCH_SIZE
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let mut ids = std::collections::HashSet::new();
        let mut visits = Vec::with_capacity(request.visits.len());
        for visit in &request.visits {
            if !pending.request.targets.contains(&visit.task_id) || !ids.insert(&visit.task_id) {
                return Err(EntryError::Rejected.rpc_error());
            }
            let after = if visit.page_token.is_empty() {
                Some(0)
            } else {
                visit.page_token.parse().ok()
            };
            visits.push((TaskId(visit.task_id.clone()), after));
        }
        let pages = self
            .lifecycle
            .read_wait_report_batch(
                &prepared_principal(pending, placement),
                &placement.seat.run,
                &visits,
                read_scope(pending, placement, &|| {
                    self.confirm_recoverable_observation(pending)
                }),
            )
            .await
            .map_err(crate::formation_reads::read_error)?;
        self.confirm_recoverable_observation(pending)
            .map_err(prepared_observation_error)?;
        let mut result = WaitReportBatch::default();
        let mut remaining = WAIT_BATCH_RESPONSE_BYTES - 6;
        for ((task, _), page) in visits.into_iter().zip(pages) {
            let task_id = task.0.clone();
            let outcome = match page {
                Ok(page) => Outcome::Page(Box::new(crate::formation_reads::report_page(
                    task, page, 0,
                )?)),
                Err(WaitReportItemError::Denied) => {
                    Outcome::Rejection(WaitReportRejection::Denied.into())
                }
                Err(WaitReportItemError::InvalidPosition) => {
                    Outcome::Rejection(WaitReportRejection::InvalidPosition.into())
                }
            };
            let mut visit = WaitReportVisitResult {
                task_id,
                outcome: Some(outcome),
                ..Default::default()
            };
            let size = wait_visit_size(&visit);
            if size > remaining {
                if result.visits.is_empty() {
                    visit.outcome =
                        Some(Outcome::Rejection(WaitReportRejection::PageTooLarge.into()));
                    if wait_visit_size(&visit) > remaining {
                        return Err(ConnectError::resource_exhausted(
                            "Wait response limit exceeded",
                        ));
                    }
                    result.visits.push(visit);
                }
                break;
            }
            remaining -= size;
            result.visits.push(visit);
        }
        Ok(result)
    }

    pub(super) async fn prepared_report_page(
        &self,
        pending: &PreparedEntry,
        request: ListAssignmentReportsRequest,
    ) -> Result<ListAssignmentReportsResponse, ConnectError> {
        let [placement] = pending.placements.as_slice() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        if request.run_id != placement.seat.run.0
            || !pending.request.targets.contains(&request.assignment_id)
            || !matches!(pending.request.route, Route::TaskRead | Route::TaskWait)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let live = || self.confirm_recoverable_observation(pending);
        let response = crate::formation_reads::list_reports_with_entry(
            &self.lifecycle,
            &prepared_principal(pending, placement),
            request,
            Some(read_scope(pending, placement, &live)),
        )
        .await?;
        live().map_err(prepared_observation_error)?;
        Ok(response.body)
    }
}
