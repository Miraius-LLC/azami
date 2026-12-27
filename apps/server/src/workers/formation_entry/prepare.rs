use super::*;
use crate::{
    observations::{PaneView, ProjectedPane},
    workers::{caller_seating_proof, member_binding_rejected},
};

fn placement_read(placements: &[MemberPlacement]) -> Response<PrepareFormationEntryResponse> {
    Response::new(PrepareFormationEntryResponse {
        version: azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION,
        actors: placements.iter().map(formation_entry_actor).collect(),
        ..Default::default()
    })
    .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))
}

fn reads_unseated_directory(route: Route) -> bool {
    matches!(
        route,
        Route::TeamShow | Route::MemberShow | Route::MemberList | Route::TeamList | Route::PaneList
    )
}

impl WorkerTransport {
    fn with_formation_caller<T>(
        &self,
        binding: &SeatBinding,
        route: Option<Route>,
        project: impl FnOnce(&str, &ProjectedPane) -> T,
    ) -> Result<Option<T>, ConnectError> {
        let proof = |pane: &ProjectedPane| {
            let observed = &pane.observation;
            caller_seating_proof(
                &binding.session_id,
                observed.session_id(),
                observed.can_seat_or_deliver(),
            )
        };
        let unavailable =
            || crate::run_commands::ledger_error(LedgerError::MemberObservationUnavailable);
        let seating = matches!(route, Some(Route::MemberSeating | Route::MemberRebind));
        let owned = ExternalSession::classify(&binding.session_id).is_owned_codex();
        let observation = self
            .connections
            .with_active_projection(&binding.node_id, |generation, projection| match projection
                .pane(&binding.pane_id)
            {
                PaneView::Current(pane) if owned => pane
                    .observation
                    .owned_codex()
                    .filter(|launch| launch.session() == binding.session_id)
                    .map(|_| Some(project(generation, pane)))
                    .ok_or_else(member_binding_rejected),
                PaneView::Current(pane) => match proof(pane)? {
                    Some(seatable) if seatable || !seating => Ok(Some(project(generation, pane))),
                    None if !seating => Ok(None),
                    _ => Err(unavailable()),
                },
                PaneView::Stale(pane) if proof(pane).is_err() => Err(member_binding_rejected()),
                PaneView::Unavailable if projection.is_current() && !owned && route.is_some() => {
                    Err(unavailable())
                }
                PaneView::Unavailable if projection.is_current() => Err(member_binding_rejected()),
                _ => Ok(None),
            })
            .transpose()?
            .flatten();
        if owned && observation.is_none() {
            return Err(member_binding_rejected());
        }
        Ok(observation)
    }

    pub(in crate::workers) fn formation_observation(
        &self,
        binding: &SeatBinding,
    ) -> Result<Option<(CallerObservation, String)>, ConnectError> {
        self.with_formation_caller(binding, None, |generation, pane| {
            (
                CallerObservation::new(generation, pane),
                pane.revision.opaque_token(),
            )
        })
    }

    pub(super) fn caller_observation(
        &self,
        binding: &SeatBinding,
    ) -> Result<Option<CallerObservation>, ConnectError> {
        self.with_formation_caller(binding, None, CallerObservation::new)
    }

    pub(super) fn entry_observation(
        &self,
        route: Route,
        binding: &SeatBinding,
    ) -> Result<Option<CallerObservation>, ConnectError> {
        let observation =
            self.with_formation_caller(binding, Some(route), CallerObservation::new)?;
        if observation.is_none() && permits_observation_gap(route) {
            self.connections.check_last_caller_observation(binding)?;
        }
        Ok(observation)
    }

    pub(in crate::workers) async fn prepare_formation_scope(
        &self,
        ctx: &RequestContext,
        mut request: PrepareFormationEntryRequest,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let placement_only =
            request.version == azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION;
        if placement_only {
            request.version = 1;
        }
        let mut scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;
        let native_placement = placement_only && request.owned_actor.as_option().is_none();
        if native_placement
            && (scope.route != Route::TaskList
                || scope.team.is_none()
                || !ExternalSession::classify(&request.session_id).is_native()
                || !request.owned_generation.is_empty()
                || request.include_waiting_messages)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        // The tool channel supplies its restricted actor. A verified CLI caller
        // uses the ordinary Member authorization for its current placement.
        scope.cli_owned = request.owned_actor.as_option().is_none()
            && ExternalSession::classify(&request.session_id).is_owned_codex()
            && !request.owned_generation.is_empty();
        if !scope.cli_owned
            && (!ExternalSession::classify(&request.session_id).is_native()
                || request.owned_actor.as_option().is_some()
                || !request.owned_generation.is_empty())
        {
            return self
                .prepare_owned_scope(ctx, request, scope, placement_only)
                .await;
        }
        let team_name = request
            .team_name
            .as_deref()
            .map(azami_formation::TeamName::parse_selector)
            .transpose()
            .map_err(|_| EntryError::InvalidScope.rpc_error())?;
        let (origin, digest) = request_credential(ctx)?;
        let (node_id, counts) = if request.include_waiting_messages {
            let counts = self
                .storage
                .authenticate_worker_with_inbox(
                    origin,
                    &digest,
                    &request.pane_id,
                    &request.session_id,
                )
                .await
                .map_err(|_| super::super::registry_unavailable())?;
            let node_id = counts
                .first()
                .ok_or_else(|| ConnectError::unauthenticated("Worker credential rejected"))?
                .node_id
                .clone();
            (node_id, counts)
        } else {
            (
                self.authenticate_credential(origin, &digest).await?,
                Vec::new(),
            )
        };
        let binding = SeatBinding {
            window_id: None,
            node_id,
            pane_id: std::mem::take(&mut request.pane_id),
            session_id: std::mem::take(&mut request.session_id),
        };
        let expected_generation = scope.cli_owned.then_some(request.owned_generation.as_str());
        let observe = |route| {
            if let Some(expected) = expected_generation {
                return self
                    .caller_observation(&binding)
                    .ok()
                    .flatten()
                    .filter(|current| current.generation == expected)
                    .map(Some)
                    .ok_or_else(|| EntryError::Rejected.rpc_error());
            }
            self.entry_observation(route, &binding)
        };
        let issue_scope =
            |scope, placements, observation| -> ServiceResult<PrepareFormationEntryResponse> {
                let mut response = self.prepare_observed_scope(
                    scope,
                    placements,
                    origin,
                    digest,
                    &binding,
                    observation,
                )?;
                for actor in &mut response.body.actors {
                    if let Some(count) = counts.iter().find(|count| {
                        count.placement_event_id.as_deref()
                            == Some(actor.placement_event_id.as_str())
                    }) {
                        actor.waiting_messages =
                            u32::try_from(count.waiting_messages).unwrap_or(u32::MAX);
                    }
                }
                Ok(response)
            };
        let selected_team = scope.team.as_ref().map(|value| RunId(value.clone()));
        if scope.route == Route::MessageSent {
            let mut placements = self
                .storage
                .sent_message_seats(&binding, (origin, &digest), selected_team.as_ref())
                .await
                .map_err(crate::workers::team_messages::message_error)?;
            if placements.is_empty() {
                return Err(crate::workers::team_messages::source_required());
            }
            let mut scope = scope;
            if let Some(name) = &team_name {
                scope.team = Some(select_named_team(name, &mut placements, false)?);
            }
            let observation = observe(scope.route)?.ok_or_else(|| {
                ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
            })?;
            return issue_scope(scope, placements, Some(observation));
        }
        let authorization_scope = team_name.as_ref().map(|_| scope.clone());
        let missing_task_coordinators = AtomicUsize::new(0);
        let unavailable_recipients = std::sync::Mutex::new(HashMap::new());
        let task_recipient = match (scope.route, scope.targets.as_slice()) {
            (Route::TaskCreate, [recipient]) => Some(recipient.clone()),
            _ => None,
        };
        let record_unavailable_recipient =
            |run: &azami_formation::Run, role: &azami_formation::RoleId| {
                if role != &run.start_facts().definition.coordinator
                    || !task_recipient
                        .as_ref()
                        .is_some_and(|recipient| run.select_seated_member(recipient).is_none())
                {
                    return;
                }
                use azami_protocol::azami::v1::{MessageRecipient, RecipientSelection};
                let mut recipients: Vec<_> = run
                    .effective_roles()
                    .filter_map(|role| {
                        let member = run.occupant(&role.id)?;
                        run.seat_binding(member)?;
                        Some(MessageRecipient {
                            member_id: member.0.clone(),
                            role_id: role.id.0.clone(),
                            ..Default::default()
                        })
                    })
                    .collect();
                recipients.sort_unstable_by(|left, right| left.member_id.cmp(&right.member_id));
                unavailable_recipients.lock().unwrap().insert(
                    run.id().0.clone(),
                    RecipientSelection {
                        team_id: run.id().0.clone(),
                        recipients,
                        ..Default::default()
                    },
                );
            };
        let full_task = match (scope.route, scope.targets.as_slice()) {
            (Route::TaskRead, [task]) if azami_formation::ShortReference::parse(task).is_none() => {
                Some(azami_formation::TaskId(task.clone()))
            }
            _ => None,
        };
        let record_missing_task = |run: &azami_formation::Run, role: &azami_formation::RoleId| {
            if role == &run.start_facts().definition.coordinator
                && full_task
                    .as_ref()
                    .is_some_and(|task| run.task(task).is_none())
            {
                missing_task_coordinators.fetch_add(1, Ordering::Relaxed);
            }
        };
        let authorize = |run: &azami_formation::Run,
                         member: &azami_formation::MemberId,
                         role: &azami_formation::RoleId| {
            authorization_scope.as_ref().is_none_or(|scope| {
                let permitted = scope.permits_named_team(run, member, role, &binding);
                if !permitted {
                    // Keep named Team eligibility unchanged. An existing match
                    // takes precedence over a missing Task in another Team.
                    record_missing_task(run, role);
                    if task_recipient.is_some() {
                        record_unavailable_recipient(run, role);
                    }
                }
                permitted
            })
        };
        let short_targets = matches!(
            scope.route,
            Route::TaskRead
                | Route::TaskWrite
                | Route::TaskWait
                | Route::TaskClose
                | Route::TaskCancel
        ) && scope
            .targets
            .iter()
            .any(|id| azami_formation::ShortReference::parse(id).is_some());
        let short_team = team_name
            .as_ref()
            .is_some_and(|name| azami_formation::ShortReference::parse(name.as_str()).is_some());
        let query = MemberEntryQuery {
            binding: &binding,
            authorize: team_name
                .as_ref()
                .filter(|_| !short_targets && !short_team && scope.route != Route::MessageWrite)
                .map(|_| match scope.route {
                    Route::TaskWait => MemberEntryAuthorization::Prefer(&authorize),
                    _ => MemberEntryAuthorization::Require(&authorize),
                }),
            team_name: team_name.as_ref(),
            team: selected_team.as_ref(),
            allow_ended_coordinator: scope.route == Route::TeamShow
                && selected_team.is_some()
                && team_name.is_none(),
            infer_task: scope.infers_task(),
        };
        if let Some(message) = request.message_write.into_option() {
            use crate::workers::team_messages::{
                message_destination, message_error, source_required,
            };
            use azami_storage::messages::MessageEntryIntent;

            let body = message
                .body_sha256
                .as_slice()
                .try_into()
                .map_err(|_| EntryError::InvalidScope.rpc_error())?;
            if scope.payload_digest != Intent::MessageWrite(body).payload_digest() {
                return Err(EntryError::InvalidScope.rpc_error());
            }
            let intent = match &scope.command_id {
                Some(id) if message.destination.is_none() => MessageEntryIntent::Resume(id.clone()),
                None => MessageEntryIntent::Fresh(message_destination(message.destination)?),
                Some(_) => return Err(EntryError::InvalidScope.rpc_error()),
            };
            return self
                .storage
                .prepare_entry_message(
                    MemberEntryQuery {
                        team_name: None,
                        ..query
                    },
                    (origin, &digest),
                    intent,
                    body,
                    |mut placements| {
                        if let Some(name) = &team_name
                            && !placements.is_empty()
                        {
                            select_named_team(name, &mut placements, false)?;
                        }
                        let [placement] = placements.as_slice() else {
                            return Err(source_required());
                        };
                        observe(scope.route)?;
                        Ok((placement.clone(), ()))
                    },
                    |placement, (), command_id| {
                        #[cfg(test)]
                        if let Some(update) = self
                            .before_message_observation_recheck
                            .lock()
                            .unwrap()
                            .take()
                        {
                            update(&self.connections);
                        }
                        let observation = observe(scope.route)?;
                        let mut scope = scope.clone();
                        scope.team = Some(placement.seat.run.0.clone());
                        scope.command_id = Some(command_id.clone());
                        let mut response = issue_scope(scope, vec![placement], observation)?;
                        response.body.message_command_id = command_id;
                        Ok(response)
                    },
                )
                .await
                .map_err(message_error)?;
        }
        let seating = std::sync::Mutex::new(HashMap::new());
        let infer_close =
            scope.route == Route::TaskClose && scope.targets.is_empty() && !scope.reconcile_only;
        let close_candidates = std::sync::Mutex::new(HashMap::new());
        let replay = scope
            .reconcile_only
            .then(|| scope.command_id.clone())
            .flatten();
        let issue = |mut scope: RequestedEntry,
                     mut placements: Vec<MemberPlacement>,
                     unseated,
                     authorized| {
            if native_placement {
                return Ok(match self.caller_observation(&binding) {
                    Ok(Some(_)) => Ok(placement_read(&placements)),
                    Ok(None) => Err(ConnectError::unavailable(
                        azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                    )),
                    Err(error) if error.code == connectrpc::ErrorCode::PermissionDenied => {
                        Ok(placement_read(&[]))
                    }
                    Err(error) => Err(error),
                });
            }
            let observation = match observe(scope.route) {
                Ok(observation) => observation,
                Err(error) => return Ok(Err(error)),
            };
            if unseated || (scope.route == Route::PaneList && placements.is_empty()) {
                return Ok(Err(ConnectError::failed_precondition(
                    "member_pane_unseated",
                )));
            }
            if query.allow_ended_coordinator && placements.is_empty() {
                return Ok(Err(ConnectError::not_found("run_not_found")));
            }
            if observation.is_none()
                && !(permits_observation_gap(scope.route) && authorized && !placements.is_empty())
            {
                return Ok(Err(if authorized && !placements.is_empty() {
                    ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
                } else {
                    crate::workers::member_binding_rejected()
                }));
            };
            // Both callbacks count only current seats verified by the storage
            // query. Match one coordinator without weakening Team selection.
            let solely_missing = if team_name.is_some() {
                placements.is_empty()
            } else {
                placements.len() == 1
            };
            if solely_missing && missing_task_coordinators.load(Ordering::Relaxed) == 1 {
                return Ok(Err(ConnectError::failed_precondition(
                    "assignment_not_found",
                )));
            }
            if let Some(name) = &team_name {
                match select_named_team(
                    name,
                    &mut placements,
                    scope.route == Route::TaskWrite && query.infer_task,
                ) {
                    Ok(team) => scope.team = Some(team),
                    Err(error) => {
                        let mut unavailable = unavailable_recipients.lock().unwrap();
                        if placements.is_empty() && unavailable.len() == 1 {
                            let selection = unavailable.drain().next().unwrap().1;
                            return Ok(Err(crate::run_commands::recipient_unavailable()
                                .with_detail(connectrpc::ErrorDetail::from_message(
                                    "azami.v1.RecipientSelection",
                                    &selection,
                                ))));
                        }
                        return Ok(Err(error));
                    }
                }
            }
            if let Err(error) = resolve_entry_targets(&mut scope, &mut placements) {
                return Ok(Err(error));
            }
            if infer_close {
                let placement = &placements[0];
                let Some(tasks) = close_candidates
                    .lock()
                    .expect("Task closure candidates")
                    .remove(&placement.seat.run)
                else {
                    return Ok(Err(ConnectError::permission_denied("team_actor_required")));
                };
                if let Err(error) = select_task_to_close(&mut scope, tasks) {
                    return Ok(Err(error));
                }
            }
            // A write with the original Command ID still needs to reach the
            // writer to reconcile its historical recipient before any refusal.
            let recipient_selection =
                task_recipient
                    .as_ref()
                    .and(placements.first())
                    .and_then(|placement| {
                        unavailable_recipients
                            .lock()
                            .unwrap()
                            .remove(&placement.seat.run.0)
                    });
            let view = if scope.route == Route::MemberSeating {
                let [placement] = placements.as_slice() else {
                    return Ok(Err(EntryError::InvalidScope.rpc_error()));
                };
                scope.team = Some(placement.seat.run.0.clone());
                let Some(seating) = seating
                    .lock()
                    .expect("picker seating")
                    .remove(&placement.seat.run)
                else {
                    return Ok(Err(EntryError::InvalidScope.rpc_error()));
                };
                Some(azami_protocol::azami::v1::ReadPickerViewResponse {
                    seating: Some(seating).into(),
                    caller_node_id: binding.node_id.clone(),
                    panes: self.connections.picker_panes_for(Some(&binding.node_id)),
                    ..Default::default()
                })
            } else {
                None
            };
            let response = issue_scope(scope, placements, observation);
            Ok(response.map(|mut response| {
                response.body.seating_view = view.into();
                response.body.task_recipient_selection = recipient_selection.into();
                response
            }))
        };
        let reconcile = async |scope: RequestedEntry, command: &str| {
            let recipient = scope
                .targets
                .first()
                .filter(|_| scope.route == Route::TaskCreate)
                .cloned();
            self.storage
                .with_member_command_reconciliation(
                    query,
                    (origin, &digest),
                    command,
                    recipient.as_deref(),
                    |record| {
                        let Some((placement, record)) = record else {
                            return Ok(Err(unknown_command_outcome()));
                        };
                        let observation = match observe(scope.route) {
                            Ok(observation)
                                if observation.is_some()
                                    || permits_observation_gap(scope.route) =>
                            {
                                observation
                            }
                            Ok(None) => {
                                // The recorded seat matched, but a replacement
                                // Server may still be waiting for observations.
                                return Ok(Err(ConnectError::unavailable(
                                    azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE,
                                )));
                            }
                            _ => return Ok(Err(unknown_command_outcome())),
                        };
                        let mut scope = scope;
                        scope.team = Some(placement.seat.run.0.clone());
                        if let RecordedMemberCommand::Report { task, .. }
                        | RecordedMemberCommand::TaskClose { task } = &record
                        {
                            // Preserve explicit targets during validation.
                            let inferred = scope.targets.is_empty().then(|| task.0.clone());
                            if let Some(task) = inferred {
                                scope.targets.push(task);
                            }
                        }
                        if let Err(error) =
                            validate_recorded_intent(&scope, &placement.seat.run.0, record)
                        {
                            return Ok(Err(error));
                        }
                        Ok(issue_scope(scope, vec![placement], observation))
                    },
                )
                .await
        };
        let route = scope.route;
        let scope_payload_digest = scope.payload_digest;
        let mut result = match replay {
            Some(command) => reconcile(scope, &command).await,
            None => {
                let distinguish_unseated =
                    native_placement || reads_unseated_directory(scope.route) || team_name.is_some();
                let has_directory_owner = AtomicBool::new(false);
                let fresh = self.storage
                    .with_member_entry_task_targets(
                        (query, if short_targets { &scope.targets } else { &[] }),
                        (origin, &digest),
                        if native_placement {
                            MemberEntryAccess::ReadSnapshot
                        } else {
                            placement_access(scope.route)
                        },
                        distinguish_unseated,
                        |run, placement, short_targets| {
                            if scope.route == Route::TeamList {
                                let Ok((_, coordinator)) =
                                    azami_application::member_team_directory_owner(
                                        run,
                                        &placement.seat.role,
                                    )
                                else {
                                    return false;
                                };
                                has_directory_owner.fetch_or(coordinator, Ordering::Relaxed);
                                true
                            } else {
                                let authorized = operation_authorized(
                                    &scope,
                                    run,
                                    placement,
                                    &binding,
                                    short_targets,
                                );
                                if team_name.is_none() {
                                    record_missing_task(run, &placement.seat.role);
                                    if !authorized && task_recipient.is_some() {
                                        record_unavailable_recipient(run, &placement.seat.role);
                                    }
                                }
                                if authorized && infer_close {
                                    close_candidates.lock().expect("Task closure candidates")
                                        .entry(run.id().clone())
                                        .or_insert_with(|| run.tasks_ready_to_close().map(|task| {
                                            azami_protocol::azami::v1::TaskCloseCandidate {
                                                task_id: task.id.0.clone(),
                                                summary: task.summary.clone(),
                                                member_id: task.member.0.clone(),
                                                ..Default::default()
                                            }
                                        }).collect());
                                }
                                if authorized && scope.route == Route::MemberSeating {
                                    seating.lock().expect("picker seating")
                                        .entry(run.id().clone())
                                        .or_insert_with(|| crate::run_commands::picker_seating(run));
                                }
                                authorized
                            }
                        },
                        |placements, unseated, authorized, targets| {
                            let authorized = authorized
                                && (scope.route != Route::TeamList
                                    || has_directory_owner.load(Ordering::Relaxed));
                            let mut scope = scope.clone();
                            if let Some(targets) = targets {
                                scope.targets = targets;
                                scope.team = placements
                                    .first()
                                    .map(|placement| placement.seat.run.0.clone());
                            }
                            issue(scope, placements, unseated, authorized)
                        },
                    )
                    .await;
                if scope.route == Route::TeamClose
                    && let Some(command) = scope.command_id.as_deref()
                    && matches!(&fresh, Ok(Err(error)) if matches!(error.message.as_deref(), Some("member_selection_no_match" | "member_pane_unseated" | "run_ended")))
                {
                    let mut lookup = scope.clone();
                    lookup.reconcile_only = true;
                    if let Ok(Ok(response)) = reconcile(lookup, command).await {
                        return Ok(response);
                    }
                }
                fresh
            }
        }
        .map_err(preparation_storage_error)?;
        if let (Ok(response), Some(intent)) = (&mut result, request.seating_lookup) {
            if Intent::MemberSeating(&intent).payload_digest() != scope_payload_digest {
                return Err(EntryError::Rejected.rpc_error());
            }
            let token = response
                .headers
                .get(FORMATION_PREPARATION_HEADER)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| EntryError::Rejected.rpc_error())?;
            let pending = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex")
                .inspect(token, Instant::now())
                .ok_or_else(|| EntryError::Rejected.rpc_error())?;
            let [placement] = pending.placements.as_slice() else {
                return Err(EntryError::InvalidScope.rpc_error());
            };
            let mut actor = prepared_principal(&pending, placement);
            if let RunPrincipal::Member {
                placement_event, ..
            } = &mut actor
            {
                *placement_event = Some(placement.event_id.clone());
            }
            let intent = crate::run_commands::canonical_member_seating_intent(
                &intent,
                &placement.seat.run,
                &placement.seat.member,
            )?;
            let command = pending
                .request
                .command_id
                .as_deref()
                .ok_or_else(|| EntryError::InvalidScope.rpc_error())?;
            if let Some(committed) = crate::run_commands::read_committed_seating(
                &self.lifecycle,
                &actor,
                &placement.seat.run,
                command,
                &intent,
                || self.confirm_entry_live(&pending),
            )
            .await?
            {
                response.body.seating_view =
                    Some(azami_protocol::azami::v1::ReadPickerViewResponse {
                        seating: Some(committed).into(),
                        committed_seating_run_id: Some(placement.seat.run.0.clone()),
                        ..Default::default()
                    })
                    .into();
            }
        }
        if let Err(error) = &result
            && let Some(
                reason @ ("member_pane_unseated"
                | "member_selection_no_match"
                | "team_name_not_found"),
            ) = error.message.as_deref()
        {
            tracing::info!(
                reason,
                ?route,
                team_id = ?selected_team.as_ref().map(|team| team.0.as_str()),
                team_name = ?team_name.as_ref().map(azami_formation::TeamName::as_str),
                node_id = ?binding.node_id,
                pane_id = ?binding.pane_id,
                session_id = ?binding.session_id,
                "Formation preparation found no eligible seat"
            );
        }
        result
    }

    async fn prepare_owned_scope(
        &self,
        ctx: &RequestContext,
        request: PrepareFormationEntryRequest,
        mut scope: RequestedEntry,
        placement_only: bool,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let Some(actor) = request.owned_actor.into_option() else {
            return Err(EntryError::Rejected.rpc_error());
        };
        let task = match (scope.route, scope.targets.as_slice()) {
            (Route::TaskList, []) => None,
            (Route::TaskWrite, [task]) => Some(azami_formation::TaskId(task.clone())),
            _ => return Err(EntryError::Rejected.rpc_error()),
        };
        let selecting = actor.placement_event_id.is_empty();
        if request.owned_generation.is_empty()
            || (selecting && scope.route != Route::TaskList)
            || (!selecting && (actor.team_id.is_empty() || actor.member_id.is_empty()))
            || scope.team.as_deref().unwrap_or_default() != actor.team_id
            || request.team_name.is_some()
            || scope.reconcile_only
            || (placement_only && scope.route != Route::TaskList)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let (origin, digest) = request_credential(ctx)?;
        let binding = SeatBinding {
            node_id: self.authenticate_credential(origin, &digest).await?,
            pane_id: request.pane_id,
            session_id: request.session_id,
            window_id: None,
        };
        let team = (!actor.team_id.is_empty()).then_some(RunId(actor.team_id));
        let matches_member = |run: &azami_formation::Run,
                              member: &azami_formation::MemberId,
                              role: &azami_formation::RoleId| {
            (actor.member_id.is_empty() || member.0 == actor.member_id)
                && ((placement_only && !selecting)
                    || role != &run.start_facts().definition.coordinator)
                && task.as_ref().is_none_or(|task| {
                    run.task(task)
                        .is_some_and(|task| &task.task().member == member)
                })
        };
        self.storage
            .with_member_entry_authority(
                MemberEntryQuery {
                    binding: &binding,
                    team: team.as_ref(),
                    team_name: None,
                    authorize: Some(MemberEntryAuthorization::Require(&matches_member)),
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                (origin, &digest),
                if placement_only {
                    MemberEntryAccess::ReadSnapshot
                } else {
                    placement_access(scope.route)
                },
                false,
                |_, _| true,
                |placements, _, _| {
                    let [placement] = placements.as_slice() else {
                        return Err(LedgerError::SeatBindingChanged);
                    };
                    if !selecting && placement.event_id != actor.placement_event_id {
                        return Err(LedgerError::SeatBindingChanged);
                    }
                    let observation = self
                        .caller_observation(&binding)
                        .ok()
                        .flatten()
                        .filter(|current| current.generation == request.owned_generation)
                        .ok_or(LedgerError::SeatBindingChanged)?;
                    if placement_only {
                        return Ok(Ok(placement_read(std::slice::from_ref(placement))));
                    }
                    scope.team = Some(placement.seat.run.0.clone());
                    Ok(self.prepare_observed_scope(
                        scope,
                        placements,
                        origin,
                        digest,
                        &binding,
                        Some(observation),
                    ))
                },
            )
            .await
            .map_err(preparation_storage_error)?
    }

    fn prepare_observed_scope(
        &self,
        scope: RequestedEntry,
        placements: Vec<MemberPlacement>,
        origin: &str,
        digest: [u8; 32],
        binding: &SeatBinding,
        observation: Option<CallerObservation>,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        let actors = placements
            .iter()
            .map(|placement| FormationEntryActor {
                team_id: placement.seat.run.0.clone(),
                team_name: placement
                    .seat
                    .team_name
                    .as_ref()
                    .map(|name| name.as_str().to_owned()),
                member_id: placement.seat.member.0.clone(),
                placement_event_id: placement.event_id.clone(),
                ..Default::default()
            })
            .collect();
        let (proof, issuer) = {
            let mut preparations = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex");
            let proof = preparations
                .issue(
                    PreparedEntry {
                        request: scope.clone(),
                        origin: origin.to_owned(),
                        worker_digest: digest,
                        binding: binding.clone(),
                        observation,
                        placements,
                    },
                    Instant::now(),
                    self.lifetimes.member_credential(),
                )
                .map_err(EntryError::rpc_error)?;
            (proof, preparations.issuer.clone())
        };
        preparation_response(
            proof,
            issuer,
            PrepareFormationEntryResponse {
                actors,
                target_ids: scope.targets,
                capabilities: match scope.route {
                    Route::TaskWait | Route::TaskWaitOpen => {
                        vec![azami_protocol::formation_entry::WAIT_BATCH_CAPABILITY.to_owned()]
                    }
                    Route::TaskRead => {
                        vec![
                            azami_protocol::formation_entry::LATEST_TASK_REPORT_CAPABILITY
                                .to_owned(),
                        ]
                    }
                    _ => Vec::new(),
                },
                ..Default::default()
            },
        )
    }
}
