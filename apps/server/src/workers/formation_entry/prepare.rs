use super::*;

impl WorkerTransport {
    pub(in crate::workers) fn formation_observation(
        &self,
        binding: &SeatBinding,
    ) -> Result<Option<(String, String)>, ConnectError> {
        use crate::observations::PaneView;

        if self.connections.stock_codex_retired()
            && azami_storage::is_stock_codex_session(&binding.session_id)
        {
            return Err(crate::workers::stock_codex_rejected());
        }
        self.connections
            .with_active_projection(&binding.node_id, |generation, projection| match projection
                .pane(&binding.pane_id)
            {
                PaneView::Current(pane) => {
                    let Some(session) = &pane.observation.session else {
                        return Ok(None);
                    };
                    if self.connections.stock_codex_retired() && session.is_stock_codex() {
                        return Err(crate::workers::stock_codex_rejected());
                    }
                    if session.session_id != binding.session_id {
                        return Err(crate::workers::member_binding_rejected());
                    }
                    Ok(Some((generation.to_owned(), pane.revision.opaque_token())))
                }
                PaneView::Stale(pane)
                    if pane
                        .observation
                        .session
                        .as_ref()
                        .is_some_and(|session| session.session_id != binding.session_id) =>
                {
                    Err(crate::workers::member_binding_rejected())
                }
                PaneView::Unavailable if projection.is_current() => {
                    Err(crate::workers::member_binding_rejected())
                }
                _ => Ok(None),
            })
            .unwrap_or(Ok(None))
    }

    pub(super) fn entry_observation(
        &self,
        route: Route,
        binding: &SeatBinding,
    ) -> Result<Option<(String, String)>, ConnectError> {
        if ExternalSession::classify(&binding.session_id).is_owned_codex() {
            return self
                .connections
                .owned_revision(binding)
                .map(Some)
                .ok_or_else(crate::workers::member_binding_rejected);
        }
        let observation = self.formation_observation(binding)?;
        if observation.is_none()
            && permits_observation_gap(route)
            && self.connections.last_observation_conflicts(binding)
        {
            return Err(crate::workers::member_binding_rejected());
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
            if request.owned_actor.as_option().is_none() {
                return Err(EntryError::Rejected.rpc_error());
            }
            request.version = 1;
        }
        let mut scope = RequestedEntry::try_from(&request).map_err(EntryError::rpc_error)?;
        // The tool channel supplies its restricted actor. The Message CLI
        // can also prove a process-owned launch inside a terminal host.
        scope.cli_owned = request.owned_actor.as_option().is_none()
            && (request.pane_id.starts_with("tty:")
                || matches!(
                    scope.route,
                    Route::MessageWrite | Route::MessageRead | Route::MemberSeating
                ))
            && ExternalSession::classify(&request.session_id).is_owned_codex()
            && !request.owned_generation.is_empty()
            && !request.operator_message;
        if !scope.cli_owned
            && (!ExternalSession::classify(&request.session_id).is_native()
                || request.owned_actor.as_option().is_some()
                || !request.owned_generation.is_empty())
        {
            return self
                .prepare_owned_scope(ctx, request, scope, placement_only)
                .await;
        }
        if request.operator_message {
            return self.prepare_operator_scope(ctx, request, scope).await;
        }
        if matches!(
            scope.route,
            Route::MemberRebind | Route::MemberRebindPreview
        ) && matches!(
            self.operator_for_context(ctx).await,
            Ok(RunPrincipal::Operator { .. })
        ) {
            return self.prepare_operator_scope(ctx, request, scope).await;
        }
        let team_name = request
            .team_name
            .as_deref()
            .map(azami_formation::TeamName::parse)
            .transpose()
            .map_err(|_| EntryError::InvalidScope.rpc_error())?;
        let (origin, digest) = request_credential(ctx)?;
        let binding = SeatBinding {
            window_id: None,
            node_id: self.authenticate_credential(origin, &digest).await?,
            pane_id: request.pane_id,
            session_id: request.session_id,
        };
        if scope.cli_owned
            && !self
                .connections
                .owned_revision(&binding)
                .is_some_and(|(generation, _)| generation == request.owned_generation)
        {
            return Err(EntryError::Rejected.rpc_error());
        }
        let selected_team = scope.team.as_ref().map(|value| RunId(value.clone()));
        if scope.route == Route::MessageSent {
            let mut placements = self
                .storage
                .sent_message_seats(&binding, (origin, &digest), selected_team.as_ref())
                .await
                .map_err(crate::workers::team_messages::message_error)?;
            let mut scope = scope;
            if let Some(name) = &team_name {
                scope.team = Some(select_named_team(name, &mut placements, false)?);
            }
            let observation = self.formation_observation(&binding)?.ok_or_else(|| {
                ConnectError::unavailable(azami_protocol::MEMBER_OBSERVATION_UNAVAILABLE)
            })?;
            return self.prepare_observed_scope(
                scope,
                placements,
                origin,
                digest,
                &binding,
                Some(observation),
            );
        }
        let authorization_scope = team_name.as_ref().map(|_| scope.clone());
        let missing_task_coordinators = AtomicUsize::new(0);
        let unseated_rebind_target = AtomicBool::new(false);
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
                }
                permitted
            })
        };
        let short_targets = matches!(
            scope.route,
            Route::TaskRead | Route::TaskWrite | Route::TaskWait
        ) && scope
            .targets
            .iter()
            .any(|id| azami_formation::ShortReference::parse(id).is_some());
        let query = MemberEntryQuery {
            binding: &binding,
            authorize: team_name
                .as_ref()
                .filter(|_| !short_targets && scope.route != Route::MessageWrite)
                .map(|_| match scope.route {
                    Route::TaskWait => MemberEntryAuthorization::Prefer(&authorize),
                    _ => MemberEntryAuthorization::Require(&authorize),
                }),
            team_name: team_name.as_ref(),
            team: selected_team.as_ref(),
            allow_ended_coordinator: scope.route == Route::TeamShow,
            infer_task: scope.infers_task(),
        };
        if let Some(message) = request.message_write.into_option() {
            use crate::workers::team_messages::{message_destination, message_error};
            use azami_storage::messages::{AnnouncementAudience, MessageEntryIntent};

            let body = message
                .body_sha256
                .as_slice()
                .try_into()
                .map_err(|_| EntryError::InvalidScope.rpc_error())?;
            if scope.payload_digest != Intent::MessageWrite(body).payload_digest() {
                return Err(EntryError::InvalidScope.rpc_error());
            }
            let seat_absent = |binding: &SeatBinding| self.announcement_seat_absent(binding);
            let intent = match &scope.command_id {
                Some(id) if message.destination.is_none() => MessageEntryIntent::Resume(id.clone()),
                None => MessageEntryIntent::Fresh(message_destination(
                    message.destination,
                    AnnouncementAudience {
                        response_limit: connectrpc::service::DEFAULT_MAX_MESSAGE_SIZE,
                        seat_absent: &seat_absent,
                    },
                )?),
                Some(_) => return Err(EntryError::InvalidScope.rpc_error()),
            };
            return self
                .storage
                .prepare_entry_message(
                    query,
                    (origin, &digest),
                    intent,
                    body,
                    |mut placements| {
                        if let Some(name) = &team_name {
                            select_named_team(name, &mut placements, false)?;
                        }
                        let [placement] = placements.as_slice() else {
                            return Err(ConnectError::permission_denied(
                                "message_source_seat_required",
                            ));
                        };
                        self.entry_observation(scope.route, &binding)?;
                        Ok((placement.clone(), ()))
                    },
                    |placement, (), command_id, announcement| {
                        #[cfg(test)]
                        if let Some(update) = self
                            .before_message_observation_recheck
                            .lock()
                            .unwrap()
                            .take()
                        {
                            update(&self.connections);
                        }
                        let observation = self.entry_observation(scope.route, &binding)?;
                        let mut scope = scope.clone();
                        scope.team = Some(placement.seat.run.0.clone());
                        scope.command_id = Some(command_id.clone());
                        scope.announcement = announcement;
                        let mut response = self.prepare_observed_scope(
                            scope,
                            vec![placement],
                            origin,
                            digest,
                            &binding,
                            observation,
                        )?;
                        response.body.message_command_id = command_id;
                        Ok(response)
                    },
                )
                .await
                .map_err(message_error)?;
        }
        let seating = std::sync::Mutex::new(HashMap::new());
        let replay = scope
            .reconcile_only
            .then(|| scope.command_id.clone())
            .flatten();
        let issue = |mut scope: RequestedEntry,
                     mut placements: Vec<MemberPlacement>,
                     unseated,
                     authorized| {
            let observation = match self.entry_observation(scope.route, &binding) {
                Ok(observation) => observation,
                Err(error) => return Ok(Err(error)),
            };
            if unseated {
                return Ok(Err(ConnectError::failed_precondition(
                    "member_pane_unseated",
                )));
            }
            if placements.len() == 1 && unseated_rebind_target.load(Ordering::Relaxed) {
                return Ok(Err(crate::workers::rebind::rebind_error(
                    LedgerError::TargetSessionIneligible,
                )));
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
                    Err(error) => return Ok(Err(error)),
                }
            }
            if let Err(error) = resolve_entry_targets(&mut scope, &mut placements) {
                return Ok(Err(error));
            }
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
                    panes: self.connections.picker_observations(),
                    ..Default::default()
                })
            } else {
                None
            };
            let response = self.prepare_observed_scope(
                scope,
                placements,
                origin,
                digest,
                &binding,
                observation,
            );
            Ok(response.map(|mut response| {
                response.body.seating_view = view.into();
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
                        let observation = match self.entry_observation(scope.route, &binding) {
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
                        if let RecordedMemberCommand::Report { task, .. } = &record {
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
                        Ok(self.prepare_observed_scope(
                            scope,
                            vec![placement],
                            origin,
                            digest,
                            &binding,
                            observation,
                        ))
                    },
                )
                .await
        };
        let route = scope.route;
        let scope_payload_digest = scope.payload_digest;
        let mut result = match replay {
            Some(command) => reconcile(scope, &command).await,
            None => {
                let distinguish_unseated = matches!(
                    scope.route,
                    Route::TeamShow
                        | Route::MemberShow
                        | Route::MemberList
                        | Route::TeamList
                        | Route::PaneList
                );
                let has_directory_owner = AtomicBool::new(false);
                let fresh = self.storage
                    .with_member_entry_task_targets(
                        (query, if short_targets { &scope.targets } else { &[] }),
                        (origin, &digest),
                        placement_access(scope.route),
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
                                if team_name.is_none() {
                                    record_missing_task(run, &placement.seat.role);
                                }
                                let authorized = operation_authorized(
                                    &scope,
                                    run,
                                    placement,
                                    &binding,
                                    short_targets,
                                );
                                if authorized && scope.route == Route::MemberSeating {
                                    seating.lock().expect("picker seating")
                                        .entry(run.id().clone())
                                        .or_insert_with(|| crate::run_commands::picker_seating(run));
                                }
                                if authorized && rebind_target_unseated(&scope, run) {
                                    unseated_rebind_target.store(true, Ordering::Relaxed);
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
            || request.operator_message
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
                && role != &run.start_facts().definition.coordinator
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
                        .connections
                        .owned_revision(&binding)
                        .filter(|(generation, _)| generation == &request.owned_generation)
                        .ok_or(LedgerError::SeatBindingChanged)?;
                    if placement_only {
                        return Ok(Ok(Response::new(PrepareFormationEntryResponse {
                            version: azami_protocol::formation_entry::OWNED_PLACEMENT_READ_VERSION,
                            actors: vec![formation_entry_actor(placement)],
                            ..Default::default()
                        })
                        .with_header(
                            header::CACHE_CONTROL,
                            HeaderValue::from_static("no-store"),
                        )));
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
        observation: Option<(String, String)>,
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

    async fn prepare_operator_scope(
        &self,
        ctx: &RequestContext,
        request: PrepareFormationEntryRequest,
        scope: RequestedEntry,
    ) -> Result<Response<PrepareFormationEntryResponse>, ConnectError> {
        use crate::workers::team_messages::message_error;
        use azami_protocol::azami::v1::prepare_team_message::Destination;

        let (origin, _) = request_credential(ctx)?;
        let Ok(RunPrincipal::Operator { operator_id }) = self.operator_for_context(ctx).await
        else {
            return Err(ConnectError::unauthenticated(
                "Operator credential required",
            ));
        };
        let invalid = || EntryError::InvalidScope.rpc_error();
        let rebind = matches!(
            scope.route,
            Route::MemberRebind | Route::MemberRebindPreview
        );
        if request.team_name.is_some()
            || !request.pane_id.is_empty()
            || !request.session_id.is_empty()
            || if rebind {
                request.operator_message
                    || !scope
                        .team
                        .as_deref()
                        .is_some_and(|team| team.starts_with("run:") && team.len() > 4)
            } else {
                scope.team.is_some()
                    || !matches!(scope.route, Route::MessageRead | Route::MessageWrite)
            }
        {
            return Err(invalid());
        }
        let issue = |command_id: Option<String>| {
            let mut scope = scope.clone();
            if !rebind {
                scope.command_id = command_id.clone();
            }
            let mut registry = self
                .formation_preparations
                .lock()
                .expect("Formation preparation mutex");
            let proof = registry
                .issue_proof(
                    Proof::Operator(OperatorEntry {
                        request: scope,
                        operator: operator_id.clone(),
                        origin: origin.to_owned(),
                    }),
                    Instant::now(),
                    self.lifetimes.member_credential(),
                )
                .map_err(EntryError::rpc_error)?;
            preparation_response(
                proof,
                registry.issuer.clone(),
                PrepareFormationEntryResponse {
                    message_command_id: command_id.unwrap_or_default(),
                    ..Default::default()
                },
            )
        };
        let Some(message) = request.message_write.into_option() else {
            return issue(None);
        };
        if !matches!(
            (&scope.command_id, message.destination),
            (None, Some(Destination::AllCoordinators(true))) | (Some(_), None)
        ) {
            return Err(invalid());
        }
        let body = message
            .body_sha256
            .as_slice()
            .try_into()
            .map_err(|_| invalid())?;
        if scope.payload_digest != Intent::MessageWrite(body).payload_digest() {
            return Err(invalid());
        }
        self.storage
            .prepare_operator_announcement(
                &operator_id,
                scope.command_id.as_deref(),
                body,
                azami_storage::messages::AnnouncementAudience {
                    response_limit: connectrpc::service::DEFAULT_MAX_MESSAGE_SIZE,
                    seat_absent: &|binding| self.announcement_seat_absent(binding),
                },
                |id| issue(Some(id)),
            )
            .await
            .map_err(message_error)?
    }
}
