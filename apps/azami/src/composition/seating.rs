//! Executable binding for the bundled seating popup.

mod create;
mod seats;
mod settings;

use std::{
    io::{self, IsTerminal as _},
    path::Path,
    sync::{Arc, OnceLock},
    time::Duration,
};

use azami_cli::{Failure, Language};
use azami_client::{
    Client, ListActiveTeamsRequest, ObservationFreshness, ReadPickerViewResponse,
    ReadRunStatusResponse,
};
use azami_formation::{FormationDefinition, TeamName};
use azami_i18n::MessageValue;
use azami_plugin_herdr::picker::{
    self, Activity, PickerAgent,
    bundled::*,
    panes::{Binding, LocalWindow, Pane},
    reads::{self, PaneReadFailure, READ_TIMEOUT, create_refusal},
    terminal::{MemberActivity, PaneState},
};
use azami_worker::target_resolution::Target as Resolved;
use tokio::{
    sync::mpsc,
    time::{Instant, timeout_at},
};

use crate::{
    MemberCaller, MemberConfiguration, MemberConnectionBinding, TeamStatusRead,
    brand_logo::{Background, Logo, Style},
    formation_entry::ContextViews,
    terminal_screen::{Screen, clip, plain, wrap},
};
use create::Enrolled;

struct PopupBackend {
    language: Language,
    source: OnceLock<Resolved>,
    client: OnceLock<Result<Client, &'static str>>,
}

impl PopupBackend {
    async fn source(
        &self,
        source: &str,
        window: &str,
        deadline: Instant,
    ) -> Result<Resolved, PaneReadFailure> {
        let target = timeout_at(deadline, super::adapter_targets(vec![source.to_owned()]))
            .await
            .map_err(|_| PaneReadFailure::Timeout)?
            .map_err(|_| PaneReadFailure::SourceObservation)?
            .into_iter()
            .find(|target| {
                target.source == source
                    && target.source_window.as_deref() == Some(window)
                    && target.session.is_some()
            })
            .ok_or(PaneReadFailure::SourceObservation)?;
        let original = self.source.get_or_init(|| target.clone());
        if original != &target {
            return Err(PaneReadFailure::SourceObservation);
        }
        Ok(target)
    }

    fn client(&self) -> Result<&Client, &'static str> {
        self.client
            .get_or_init(|| {
                (|| {
                    let configuration = crate::LocalWorkerConfiguration::load()?;
                    let settings = configuration.resolve()?;
                    let origin = settings
                        .server_url
                        .as_ref()
                        .ok_or(Failure::MissingFormationServerOrigin)?;
                    crate::enrolled_worker_client(
                        origin.value.as_str(),
                        settings.unary_deadline_ms.value.get(),
                    )
                })()
                .map_err(|error| node_setup_message(error, settings::public_settings().is_ok()))
            })
            .as_ref()
            .map_err(|error| *error)
    }

    async fn team_binding(
        &self,
        source: &str,
        window: &str,
        deadline: Instant,
    ) -> Result<(MemberConfiguration, Option<MemberConnectionBinding>), &'static str> {
        let target = self
            .source(source, window, deadline)
            .await
            .map_err(PaneReadFailure::label)?;
        let pane = azami_plugin::TargetId(target.target.clone());
        let session =
            azami_plugin::SessionId(target.session.clone().ok_or(reads::SOURCE_OBSERVATION)?);
        let configuration = MemberConfiguration::new(
            pane.clone(),
            MemberCaller::Observed(Arc::new(super::ResolvedAdapterMember::new(target))),
            None,
        )
        .map_err(|error| picker_connection_error(&error))?;
        let origin = configuration
            .resolve()
            .map_err(|error| picker_connection_error(&error))?
            .server_url
            .ok_or("herdr-picker-create-connect")?
            .value
            .to_string();
        let binding = MemberConnectionBinding {
            origin,
            pane,
            session,
            owned_generation: String::new(),
        };
        Ok((configuration, Some(binding)))
    }
}

async fn verify_reviewed_windows<'a>(
    bindings: impl IntoIterator<Item = &'a Binding>,
    changed: &'static str,
) -> Result<(), &'static str> {
    let local = bindings
        .into_iter()
        .filter(|binding| !binding.session.is_empty())
        .filter_map(|binding| binding.local.as_ref().map(|window| (binding, window)))
        .collect::<Vec<_>>();
    if local.is_empty() {
        return Ok(());
    }
    let targets = super::adapter_targets(
        local
            .iter()
            .map(|(_, window)| window.source.clone())
            .collect(),
    )
    .await
    .map_err(|error| picker_connection_error(&error))?;
    if local.iter().all(|(binding, window)| {
        targets.iter().any(|target| {
            target.source == window.source
                && target.source_window.as_deref() == Some(window.window.as_str())
                && target.target == binding.pane
                && target.session.as_deref() == Some(binding.session.as_str())
        })
    }) {
        Ok(())
    } else {
        Err(changed)
    }
}

impl Backend for PopupBackend {
    type Enrolled = Enrolled;
    type Team = seats::Team;
    type Addition = seats::Addition;
    type Closure = seats::ClosureReview;
    type Lookup = create::Unconfirmed;

    async fn settings_details(&self) -> SettingsDetails {
        settings::details(self.node_registered()).await
    }
    fn node_registered(&self) -> Result<(), &'static str> {
        self.client().map(|_| ())
    }
    fn parse(source: &str) -> io::Result<Formation> {
        let definition = FormationDefinition::from_toml(source)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok(Formation {
            coordinator: definition.coordinator.0,
            roles: definition.roles.into_iter().map(|role| role.id.0).collect(),
        })
    }
    fn standard_formation(name: &str) -> Option<String> {
        Some(azami_cli::default_team_formation(
            &TeamName::parse(name).ok()?,
        ))
    }
    fn valid_name(name: &str) -> bool {
        TeamName::parse(name).is_ok()
    }
    fn communication(&self, directory: Option<&Path>) -> String {
        azami_cli::formation_communication_tag(directory, self.language)
    }
    async fn resolve(&self) -> Result<Vec<Target>, &'static str> {
        super::adapter_targets(Vec::new())
            .await
            .map_err(|_| reads::SOURCE_OBSERVATION)
            .map(|targets| {
                targets
                    .into_iter()
                    .map(|target| Target {
                        source: target.source,
                        adopted: target.target,
                        session: target.session,
                        window: target.source_window,
                    })
                    .collect()
            })
    }
    async fn read(
        &self,
        source: String,
        window: String,
        team_index: usize,
        deadline: Instant,
        send: &mpsc::UnboundedSender<Update<Enrolled, seats::Team>>,
    ) -> Option<PaneReadFailure> {
        let target = match self.source(&source, &window, deadline).await {
            Ok(target) => target,
            Err(PaneReadFailure::SourceObservation) => return self.read_node(deadline, send).await,
            Err(error) => return Some(error),
        };
        let Ok(configuration) =
            crate::MemberConfiguration::for_pane(azami_plugin::TargetId(target.target.clone()))
        else {
            return Some(PaneReadFailure::Message("herdr-picker-create-connect"));
        };
        let Ok(settings) = configuration.resolve() else {
            return Some(PaneReadFailure::Message("herdr-picker-create-connect"));
        };
        load_server(target, &settings, team_index, deadline, send).await
    }
    async fn read_node(
        &self,
        deadline: Instant,
        send: &mpsc::UnboundedSender<Update<Enrolled, seats::Team>>,
    ) -> Option<PaneReadFailure> {
        let client = match self.client() {
            Ok(client) => client,
            Err(error) => return Some(PaneReadFailure::Message(error)),
        };
        match timeout_at(deadline, async {
            let node = client.inspect_worker_enrollment().await?.node_id;
            let view = client
                .read_picker_view(azami_client::ReadPickerViewRequest {
                    enrolled_current_panes: true,
                    ..Default::default()
                })
                .await?;
            Ok::<_, azami_client::ClientError>((node, view))
        })
        .await
        {
            Ok(Ok((node, view))) => {
                let _ = send.send(Update::Panes(node, observations(view)));
                let _ = send.send(Update::Enrolled(None));
                let _ = send.send(Update::Seats(Vec::new()));
                None
            }
            Ok(Err(error)) => Some(PaneReadFailure::Message(create_refusal(error.code()))),
            Err(_) => Some(PaneReadFailure::Timeout),
        }
    }

    async fn node_page(&self, page_token: String) -> Result<(Vec<TeamRow>, String), &'static str> {
        let directory = self
            .client()?
            .read_picker_view(azami_client::ReadPickerViewRequest {
                enrolled_team_directory: Some(ListActiveTeamsRequest {
                    page_token,
                    ..Default::default()
                })
                .into(),
                ..Default::default()
            })
            .await
            .map_err(|error| create_refusal(error.code()))?
            .enrolled_team_directory
            .into_option()
            .ok_or("herdr-picker-incompatible")?;
        Ok(team_rows(directory))
    }

    async fn page(
        &self,
        source: &str,
        window: &str,
        page_token: String,
    ) -> Result<(Vec<TeamRow>, String), &'static str> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let (caller, mut binding) = self.team_binding(source, window, deadline).await?;
        let (response, _) = timeout_at(
            deadline,
            crate::read_team_directory(
                ListActiveTeamsRequest {
                    page_token,
                    ..Default::default()
                },
                &mut binding,
                Some(&caller),
            ),
        )
        .await
        .map_err(|_| READ_TIMEOUT)?
        .map_err(|error| team_read_error(&error))?;
        Ok(team_rows(response))
    }

    async fn detail(&self, source: &str, window: &str, team: &str) -> Result<Status, &'static str> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let (caller, mut binding) = self.team_binding(source, window, deadline).await?;
        let detail = timeout_at(
            deadline,
            crate::read_team_status(Some(team), &mut binding, Some(&caller)),
        )
        .await
        .map_err(|_| READ_TIMEOUT)?
        .map_err(|error| match &error {
            Failure::MemberSelection(azami_cli::member_selection::SelectionError::NoMatch) => {
                "herdr-picker-team-status-denied"
            }
            Failure::MemberConnection(client)
                if matches!(client.code(), "run_not_found" | "team_actor_required") =>
            {
                "herdr-picker-team-status-denied"
            }
            _ => team_read_error(&error),
        })?;
        let detail = match detail {
            TeamStatusRead::Member(prepared) => {
                let ContextViews::Status(statuses) = prepared.views else {
                    return Err("herdr-picker-incompatible");
                };
                let [current] = statuses.as_slice() else {
                    return Err("herdr-picker-incompatible");
                };
                return Ok(status(current));
            }
            TeamStatusRead::Enrolled(summary) => summary,
        };
        let mut members = Vec::new();
        let mut vacant_role_ids = Vec::new();
        for role in detail.roles {
            if let Some(member_id) = role.member_id {
                members.push(Member {
                    member_id,
                    role_id: role.role_id,
                    is_coordinator: role.coordinator,
                    ..Member::default()
                });
            } else {
                vacant_role_ids.push(role.role_id);
            }
        }
        Ok(Status {
            run_id: detail.team_id,
            team_name: Some(detail.team_name),
            seated_roles: members.len() as u64,
            members: Some(members),
            vacant_role_ids,
            ..Status::default()
        })
    }

    fn addition(
        &self,
        team: &seats::Team,
        rows: &mut [AdditionRow],
        new_roles: bool,
    ) -> Option<seats::Addition> {
        team.review(rows, new_roles, self.language)
    }

    async fn confirm(
        &self,
        team: &seats::Team,
        addition: &seats::Addition,
        action: AdditionAction,
    ) -> Result<Option<String>, WriteError> {
        use azami_client::ClientError;
        let (actor, _) = team.source();
        let map_error = |review_again, title, failure: Failure| WriteError {
            review_again,
            title,
            message: matches!(failure, Failure::SeatingWindowOccupied { .. })
                .then(|| failure.terminal_report(self.language).message),
            next_commands: failure
                .report()
                .next_commands
                .into_iter()
                .map(str::to_owned)
                .collect(),
        };
        if matches!(action, AdditionAction::Submit { attempted: true })
            && team
                .recorded(addition)
                .await
                .map_err(|error| map_error(false, Some("herdr-picker-add-unknown"), error))?
        {
            return Ok(None);
        }
        if matches!(action, AdditionAction::Submit { .. }) {
            verify_reviewed_windows(&addition.bindings, "herdr-picker-add-changed")
                .await
                .map_err(|title| WriteError {
                    review_again: true,
                    title: Some(title),
                    message: None,
                    next_commands: Vec::new(),
                })?;
        }
        team.confirm(addition).await.map_err(|error| match error {
            Failure::MemberConnection(error) => {
                let (review_again, title) = match error {
                    ClientError::OutcomeUnknown
                    | ClientError::DeadlineExceeded
                    | ClientError::Unavailable
                    | ClientError::ServerErrorUnknown => (false, "herdr-picker-add-unknown"),
                    _ if matches!(
                        error.code(),
                        "target_session_ineligible"
                            | "seating_plan_stale"
                            | "target_selection_changed"
                            | "target_observation_stale"
                            | "target_seat_unavailable"
                            | "seat_binding_changed"
                            | "seat_identity_pending"
                    ) =>
                    {
                        (true, "herdr-picker-add-changed")
                    }
                    _ => (true, create_refusal(error.code())),
                };
                map_error(
                    review_again,
                    Some(title),
                    addition.recovery(actor).failure(error),
                )
            }
            error @ Failure::SeatingWindowOccupied { .. } => map_error(true, None, error),
            error => map_error(true, Some("herdr-picker-source-unavailable"), error),
        })
    }

    async fn adjust(
        &self,
        team: &seats::Team,
        changes: &SeatChanges,
        additions: Option<&seats::Addition>,
        command: &str,
        lookup: bool,
    ) -> Result<AdjustmentOutcome, WriteError> {
        let bindings = additions
            .into_iter()
            .flat_map(|addition| &addition.bindings)
            .chain(changes.reviewed().filter_map(|row| row.binding.as_ref()));
        if !lookup {
            verify_reviewed_windows(bindings, "herdr-picker-add-changed")
                .await
                .map_err(|title| WriteError {
                    review_again: true,
                    title: Some(title),
                    message: None,
                    next_commands: Vec::new(),
                })?;
        }
        team.adjust(changes, additions, command, lookup)
            .await
            .or_else(|failure| {
                let title = match failure {
                    Failure::MemberConnection(
                        azami_client::ClientError::OutcomeUnknown
                        | azami_client::ClientError::DeadlineExceeded
                        | azami_client::ClientError::Unavailable
                        | azami_client::ClientError::ServerErrorUnknown,
                    ) => return Ok(AdjustmentOutcome::Unknown),
                    _ => "herdr-picker-adjust-refused",
                };
                Err(WriteError {
                    review_again: true,
                    title: Some(title),
                    message: Some(failure.terminal_report(self.language).message),
                    next_commands: Vec::new(),
                })
            })
    }

    fn adjustment_id(&self) -> String {
        azami_cli::enrolled_create_id()
    }

    async fn seat_roles(
        &self,
        team: &seats::Team,
        enrolled: &Enrolled,
    ) -> Option<Vec<(String, String)>> {
        let (actor, origin) = team.source();
        let deadline = Instant::now() + Duration::from_secs(5);
        let summary = enrolled.team_summary(origin, &actor.run, deadline).await?;
        Some(
            summary
                .roles
                .into_iter()
                .filter_map(|row| Some((row.member_id?, row.role_id)))
                .collect(),
        )
    }

    async fn review_closure(
        &self,
        team: &seats::Team,
        enrolled: &Enrolled,
    ) -> Option<ClosureReview<seats::ClosureReview>> {
        let token = team.review_closure(enrolled).await?;
        Some(ClosureReview {
            status: status(&token.status),
            approved: token.can_close(),
            seats_changed: false,
            token,
        })
    }

    async fn close(
        &self,
        team: &seats::Team,
        review: &seats::ClosureReview,
        lookup: bool,
    ) -> Result<ClosureResult, CloseError> {
        let result = team
            .close(review, self.language, lookup)
            .await
            .map_err(|error| {
                let failure = error.terminal_report(self.language);
                match failure.code {
                    "client_outcome_unknown" => CloseError::Unknown,
                    "closure_seats_changed" => CloseError::Changed(failure.message),
                    _ => CloseError::Refused(failure.message),
                }
            })?;
        Ok(ClosureResult {
            closure_notices_reported: result.closure_notices_reported,
            unconfirmed_notice_roles: result.unconfirmed_notice_roles,
            notice_roles_without_window: result.notice_roles_without_window,
            notice_roles_over_capacity: result.notice_roles_over_capacity,
        })
    }

    async fn create(&self, intent: Intent) -> Result<Outcome<create::Unconfirmed>, &'static str> {
        verify_reviewed_windows(
            intent.seats.iter().map(|seat| &seat.binding),
            "herdr-picker-create-changed",
        )
        .await?;
        let config =
            crate::LocalWorkerConfiguration::load().map_err(|_| "herdr-picker-create-connect")?;
        let settings = config
            .resolve()
            .map_err(|_| "herdr-picker-create-connect")?;
        let origin = settings
            .server_url
            .as_ref()
            .ok_or("herdr-picker-create-connect")?;
        let client = crate::enrolled_worker_client(
            origin.value.as_str(),
            settings.non_replayable_unary_deadline_ms().get(),
        )
        .map_err(|error| picker_connection_error(&error))?;
        match create::confirm(client, intent)
            .await
            .map_err(|error| create_refusal(error.code()))?
        {
            create::Outcome::Created { result, lookup } => Ok(Outcome::Created {
                result: creation(result),
                lookup,
            }),
            create::Outcome::Unknown(lookup) => Ok(Outcome::Unknown {
                run_id: azami_client::start_run_id(&lookup.command),
                lookup,
            }),
        }
    }

    async fn lookup(&self, pending: &create::Unconfirmed) -> Option<Creation> {
        create::lookup(pending).await.map(creation)
    }
}

fn team_rows(response: azami_client::ListActiveTeamsResponse) -> (Vec<TeamRow>, String) {
    (
        response
            .teams
            .into_iter()
            .map(|row| TeamRow {
                team_id: row.team_id,
                team_name: row.team_name,
                coordinator_node_id: row.coordinator_node_id,
                coordinator_node_name: row.coordinator_node_name,
                seat_only: false,
            })
            .collect(),
        response.next_page_token,
    )
}

fn creation(result: azami_client::StartRunResponse) -> Creation {
    Creation {
        team_name: result.team_name,
        run_id: result.run_id,
        formation_notice_status: result.formation_notice_status,
    }
}

fn status(value: &ReadRunStatusResponse) -> Status {
    let close_input_member = value.close_unresolved_input.as_ref().and_then(|delivery| {
        let task = value.delivery_recovery.iter().find(|row| {
            row.current_delivery_id == *delivery || row.root_delivery_id == *delivery
        })?;
        value
            .member_overview
            .as_option()?
            .members
            .iter()
            .find(|member| {
                member
                    .open_tasks
                    .iter()
                    .any(|open| open.task_id == task.task_id)
            })
            .map(|member| member.member_id.clone())
    });
    Status {
        activity_visible: true,
        run_id: value.run_id.clone(),
        team_name: value.team_name.clone(),
        seated_roles: value.seated_roles,
        vacant_role_ids: value.vacant_role_ids.clone(),
        open_assignments: value.open_assignments,
        close_unresolved_input: value.close_unresolved_input.is_some(),
        close_input_member,
        members: value.member_overview.as_option().map(|overview| {
            overview
                .members
                .iter()
                .map(|member| Member {
                    member_id: member.member_id.clone(),
                    role_id: member.role_id.clone(),
                    is_coordinator: member.is_coordinator == Some(true),
                    seat: member.seat.as_option().map(|seat| MemberPlace {
                        node_id: seat.node_id.clone(),
                        pane_id: seat.pane_id.clone(),
                        node_display_name: seat.node_display_name.clone(),
                        evidence: None,
                    }),
                    activity: match member.observation.as_option() {
                        Some(observation) if observation.continuity == "stale" => {
                            MemberActivity::Stale
                        }
                        Some(observation) if observation.available => MemberActivity::Available(
                            Activity::observed(observation.activity.as_deref()),
                        ),
                        _ => MemberActivity::Unavailable,
                    },
                    open_tasks: member
                        .open_tasks
                        .iter()
                        .map(|task| OpenTask {
                            summary: task.summary.clone(),
                            has_result: task.has_result,
                        })
                        .collect(),
                })
                .collect()
        }),
    }
}
fn observations(view: ReadPickerViewResponse) -> Vec<Pane> {
    let enrolled_current_panes = view.enrolled_current_panes;
    view.panes
        .into_iter()
        .filter_map(|entry| {
            let pane = entry.pane.as_option()?;
            let current = entry.freshness == ObservationFreshness::Current;
            // The enrolled view drops the revision for occupied windows.
            // Current observations that were already ineligible carry a seating issue.
            let seated = enrolled_current_panes
                && current
                && entry.binding_revision.is_none()
                && !entry.seating_issue.is_set();
            let session = pane
                .session
                .as_option()
                .map(|session| session.session_id.clone())
                .unwrap_or_default();
            let revision = entry.binding_revision.unwrap_or_default();
            let local = (session.is_empty() && !revision.is_empty())
                .then(|| {
                    pane.window_id.clone().map(|window| LocalWindow {
                        source: pane.pane_id.clone(),
                        window,
                    })
                })
                .flatten();
            let binding = (current && (!session.is_empty() || local.is_some())).then(|| Binding {
                node: entry.node_id.clone(),
                pane: pane.pane_id.clone(),
                session,
                revision,
                local,
            });
            let mut row = Pane {
                node: entry.node_id,
                id: pane.pane_id.clone(),
                window_id: pane.window_id.clone(),
                session: binding
                    .as_ref()
                    .map_or_else(String::new, |binding| binding.session.clone()),
                label: pane.label.clone().unwrap_or_default(),
                binding,
                activity: if entry.freshness == ObservationFreshness::Current {
                    Activity::observed(
                        pane.session
                            .as_option()
                            .and_then(|session| session.activity.as_deref()),
                    )
                } else {
                    Activity::Unknown
                },
                agent: pane
                    .session
                    .as_option()
                    .and_then(|session| session.agent_runtime_id.as_deref())
                    .and_then(PickerAgent::from_runtime_id),
                ..Pane::default()
            };
            if seated {
                row.state = PaneState::Seated;
            } else {
                row.classify_observation(entry.freshness == ObservationFreshness::Stale);
            }
            Some(row)
        })
        .collect()
}

fn node_setup_message(error: Failure, settings_readable: bool) -> &'static str {
    match error {
        Failure::MissingFormationServerOrigin => "herdr-picker-endpoint-help",
        Failure::WorkerEnrollmentMissing => "herdr-picker-node-missing",
        Failure::WorkerCredentialStore => "herdr-picker-node-unreadable",
        Failure::InvalidConfiguration { .. } if settings_readable => "herdr-picker-node-unreadable",
        Failure::MemberConnection(_) => "herdr-picker-node-endpoint",
        _ => "herdr-picker-settings-error",
    }
}

fn picker_connection_error(error: &Failure) -> &'static str {
    picker_connection_failure(error).label()
}

fn picker_connection_failure(error: &Failure) -> PaneReadFailure {
    match error {
        Failure::MemberConnection(azami_client::ClientError::DeadlineExceeded)
        | Failure::MemberPreparationTimedOut { .. } => PaneReadFailure::Timeout,
        _ => PaneReadFailure::Message("herdr-picker-create-connect"),
    }
}

fn team_read_error(error: &Failure) -> &'static str {
    match error {
        Failure::MemberConnection(error) => read_error(error),
        Failure::MemberPreparationTimedOut { .. } => READ_TIMEOUT,
        _ => "herdr-picker-read-error",
    }
}

fn read_error(error: &azami_client::ClientError) -> &'static str {
    read_failure(error).label()
}

fn read_failure(error: &azami_client::ClientError) -> PaneReadFailure {
    use azami_client::ClientError;
    match error {
        ClientError::DeadlineExceeded => PaneReadFailure::Timeout,
        ClientError::ProtocolIncompatible => PaneReadFailure::Message("herdr-picker-incompatible"),
        ClientError::AuthenticationFailed
        | ClientError::RemoteAuthenticationRejected
        | ClientError::MemberCredentialRejected => PaneReadFailure::Message("herdr-picker-denied"),
        ClientError::RunRejected(_) if error.exit_code() == 6 => {
            PaneReadFailure::Message("herdr-picker-denied")
        }
        _ => PaneReadFailure::Message("herdr-picker-read-error"),
    }
}

async fn load_server(
    target: Resolved,
    settings: &azami_config::ResolvedSettings<'_>,
    team_index: usize,
    deadline: Instant,
    send: &mpsc::UnboundedSender<Update<Enrolled, seats::Team>>,
) -> Option<PaneReadFailure> {
    let Some(session) = target.session.clone().map(azami_plugin::SessionId) else {
        return Some(PaneReadFailure::SourceObservation);
    };
    let source = target.target.clone();
    let host = super::ResolvedAdapterMember::new(target);
    let enrolled = match Enrolled::new(source, &session, host, settings) {
        Ok(enrolled) => enrolled,
        Err(error) => return Some(picker_connection_failure(&error)),
    };
    let panes = async {
        let inspected = match timeout_at(deadline, enrolled.clone().inspect()).await {
            Ok(Ok(inspected)) => inspected,
            Ok(Err(error)) => return Err(picker_connection_failure(&error)),
            Err(_) => return Err(PaneReadFailure::Timeout),
        };
        match timeout_at(deadline, enrolled.panes()).await {
            Ok(Ok(view)) => {
                let panes = observations(view);
                let enrolled = Arc::new(Source {
                    node: inspected.node().to_owned(),
                    pane: inspected.pane().to_owned(),
                    session: session.0.clone(),
                    token: inspected,
                });
                let vacant_source = panes
                    .iter()
                    .filter_map(Pane::vacancy)
                    .any(|binding| enrolled.is_source(binding));
                let _ = send.send(Update::Panes(enrolled.node.clone(), panes));
                let _ = send.send(Update::Enrolled(Some(enrolled)));
                Ok(vacant_source)
            }
            Ok(Err(azami_client::ClientError::DeadlineExceeded)) | Err(_) => {
                Err(PaneReadFailure::Timeout)
            }
            Ok(Err(azami_client::ClientError::MemberBinding(
                azami_client::MemberBindingFailure::ObservationMissing
                | azami_client::MemberBindingFailure::ObservationUnavailable(_),
            ))) => Err(PaneReadFailure::SourceObservation),
            Ok(Err(error)) => Err(PaneReadFailure::Message(create_refusal(error.code()))),
        }
    };
    let team = async {
        let Some(origin) = enrolled.member_binding(settings) else {
            return Err(PaneReadFailure::Message("herdr-picker-create-connect"));
        };
        match timeout_at(deadline, enrolled.statuses(&origin, deadline)).await {
            Err(_) => Err(PaneReadFailure::Timeout),

            Ok(Ok(statuses)) => {
                let (seats, team) = seats::Team::from_statuses(statuses, &origin, team_index);
                let _ = send.send(Update::Seats(
                    seats
                        .into_iter()
                        .map(|seat| Seat {
                            run_id: seat.run_id,
                            member_id: seat.member_id,
                            role: seat.role,
                            team_name: seat.team_name,
                        })
                        .collect(),
                ));
                let Some(mut team) = team else {
                    return Ok(());
                };
                let mut status = status(&team.status);
                let read = if team.is_coordinator() {
                    team.read_seating(&enrolled, settings, deadline)
                        .await
                        .map(|view| {
                            if let Some(seating) = view.seating.as_option() {
                                for member in status.members.iter_mut().flatten() {
                                    if let Some(place) = &mut member.seat {
                                        place.evidence = seating
                                            .seats
                                            .iter()
                                            .find(|seat| {
                                                seat.member_id == member.member_id
                                                    && seat.role_id == member.role_id
                                                    && seat.node_id == place.node_id
                                                    && seat.pane_id == place.pane_id
                                            })
                                            .map(|seat| seats::evidence(&view, seat));
                                    }
                                }
                            }
                        })
                } else {
                    Ok(())
                };
                let _ = send.send(Update::Team(Box::new(Team {
                    status,
                    can_add: team.can_add(),
                    is_coordinator: team.is_coordinator(),
                    token: team,
                })));
                read
            }
            Ok(Err(error))
                if matches!(
                    &error,
                    Failure::MemberConnection(error) if error.code() == "member_pane_unseated"
                ) =>
            {
                Err(PaneReadFailure::Message("herdr-picker-source-unavailable"))
            }
            Ok(Err(error)) => Err(picker_connection_failure(&error)),
        }
    };
    reads::finish_pane_read(panes, team).await
}

pub(in crate::composition) async fn run(language: Language, json: bool) -> Result<(), Failure> {
    use azami_message::formation as notice;
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::InvalidArguments);
    }
    crate::capture_config_environment(|xdg, home| {
        let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref())
            .map_err(|_| Failure::InvalidArguments)?;
        if super::approved_terminal(&local, home.as_deref(), xdg.as_deref()).is_none() {
            return Err(Failure::PluginUnavailable { id: "herdr".into() });
        }
        Ok(())
    })?;
    let host = super::active_terminal_endpoint().and_then(|endpoint| picker::host(endpoint).ok());
    let catalog = azami_cli::product_catalog(language)
        .and_then(|catalog| catalog.with_source(picker::catalog_source(language.tag())))
        .map_err(|_| Failure::InvalidArguments)?;
    let mut screen = Screen::open(io::stdout()).map_err(Failure::OutputFailed)?;
    let style = Style::detect(io::stdout().is_terminal(), Background::Terminal);
    let logo = Logo::new(picker::LOGO_ARTWORK);
    picker::run(
        screen.output(),
        PopupBackend {
            language,
            source: OnceLock::new(),
            client: OnceLock::new(),
        },
        host,
        &Copy {
            label: &|key| catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned()),
            count: &|key, number, shown| {
                catalog
                    .render(
                        key,
                        &[
                            ("n", MessageValue::Text(&number.to_string())),
                            ("shown", MessageValue::Text(&shown.to_string())),
                        ],
                    )
                    .unwrap_or_default()
            },
            language: picker::language_label(language.tag()),
            colors: style.color_count(),
            logo: &|width, height| logo.render(width, height, style),
            clip,
            plain,
            wrap,
            member_label: notice::member_label,
        },
    )
    .await
    .map_err(Failure::OutputFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use azami_protocol::azami::v1::{
        ObservedPane, ObservedSession, PickerPaneObservation, SeatingIssue, SeatingIssueReason,
    };
    use picker::{PickerWindow, panes::place_windows};

    #[test]
    fn node_picker_keeps_an_observed_occupied_window_distinct_from_missing_observations() {
        let observed = PickerPaneObservation {
            node_id: "local".into(),
            pane: ObservedPane {
                pane_id: "pane-1".into(),
                window_id: Some("window-1".into()),
                session: ObservedSession {
                    session_id: "session-1".into(),
                    agent_runtime_id: Some("codex".into()),
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            }
            .into(),
            freshness: ObservationFreshness::Current.into(),
            // The node view strips the eligible window's revision if it is occupied.
            binding_revision: None,
            ..Default::default()
        };
        let window = PickerWindow {
            adopted: Some(("pane-1".into(), Some("session-1".into()))),
            id: "pane-1".into(),
            name: "Reviewer".into(),
            group: "Workspace".into(),
            group_id: "workspace".into(),
            nearby: true,
            activity: Activity::Idle,
            agent: Some(PickerAgent::Codex),
            agent_reported: true,
            window_id: Some("window-1".into()),
            repo_unverified: false,
        };
        let displayed = |observation, window, enrolled_current_panes| {
            place_windows(
                vec![window],
                observations(ReadPickerViewResponse {
                    enrolled_current_panes,
                    panes: vec![observation],
                    ..Default::default()
                }),
                Some("local"),
                None,
            )
            .remove(0)
        };
        let identity_pending = PickerPaneObservation {
            seating_issue: SeatingIssue {
                reason: SeatingIssueReason::IdentityPending.into(),
                ..Default::default()
            }
            .into(),
            ..observed.clone()
        };
        let stale = PickerPaneObservation {
            freshness: ObservationFreshness::Stale.into(),
            ..observed.clone()
        };
        let unmatched = PickerWindow {
            adopted: None,
            ..window.clone()
        };
        let vacant = PickerPaneObservation {
            binding_revision: Some("revision-1".into()),
            ..observed.clone()
        };

        for (row, expected) in [
            (
                displayed(identity_pending, window.clone(), true),
                PaneState::Unavailable,
            ),
            (displayed(stale, window.clone(), true), PaneState::Stale),
            (
                displayed(observed.clone(), unmatched, true),
                PaneState::Unavailable,
            ),
            (
                displayed(observed.clone(), window.clone(), false),
                PaneState::Unavailable,
            ),
        ] {
            assert!(row.state == expected);
            assert!(row.vacancy().is_none());
        }
        assert!(displayed(vacant, window.clone(), true).vacancy().is_some());
        let mut window_only = observed.clone();
        window_only.pane.get_or_insert_default().session = Default::default();
        let pending = displayed(
            window_only,
            PickerWindow {
                adopted: Some(("pane-1".into(), None)),
                ..window.clone()
            },
            true,
        );
        assert!(pending.state == PaneState::Seated);
        assert!(pending.vacancy().is_none());
        let occupied = displayed(observed, window, true);
        assert!(occupied.vacancy().is_none());
        assert!(
            occupied.state == PaneState::Seated,
            "a current occupied window should not be shown as an unavailable observation"
        );
    }
}
