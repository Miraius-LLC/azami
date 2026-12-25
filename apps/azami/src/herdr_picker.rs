//! Terminal application launched by the Herdr plugin manifest.

mod create;
mod seats;
mod terminal;
#[cfg(test)]
mod tests;

use std::{
    cell::OnceCell,
    collections::HashSet,
    io::{self, IsTerminal as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use azami_cli::{Failure, Language};
use azami_client::{
    ActiveTeam, Client, ListActiveTeamsRequest, ListActiveTeamsResponse, ObservationFreshness,
    ReadPickerViewRequest, ReadPickerViewResponse, ReadRunStatusRequest, ReadRunStatusResponse,
    SeatingIssueReason,
};
use azami_config::PublicValue;
use azami_formation::FormationDefinition;
use azami_i18n::{Catalog, CatalogError};
use azami_plugin_herdr::picker::controls::{Action, Controls, Edit, Editing, Panel, Place};
use azami_plugin_herdr::picker::panes::{self, Binding, Pane, PaneData};
use azami_plugin_herdr::picker::reads::{self, Directory, Pending, Updates};
use azami_plugin_herdr::picker::seating::{self, ConfirmationError};
use azami_plugin_herdr::picker::terminal::{PaneState, Tab};
use azami_plugin_herdr::picker::{Activity, PickerAgent, PickerOrigin, PickerWindow};
use create::{Enrolled, Outcome};
use crossterm::event::KeyCode;
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Placement {
    role: String,
    member: String,
    binding: Binding,
}

#[derive(Debug)]
struct Intent {
    formation: FormationDefinition,
    formation_toml: String,
    name: String,
    seats: Vec<Placement>,
    communication: String,
}

#[derive(Debug, PartialEq, Eq)]
enum DraftError {
    Inputs,
    Name,
    Conflict,
    Coordinator,
    Source,
}

type Draft = azami_plugin_herdr::picker::draft::Draft<FormationDefinition>;

trait FormationDraft {
    fn load(&mut self) -> io::Result<()>;
    fn cycle(&mut self, panes: &[Pane], forward: bool);
    fn review(&self) -> Result<Intent, DraftError>;
}

impl FormationDraft for Draft {
    fn load(&mut self) -> io::Result<()> {
        self.load_from(|source| {
            FormationDefinition::from_toml(source)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        })
    }

    fn cycle(&mut self, panes: &[Pane], forward: bool) {
        let count = self
            .formation
            .as_ref()
            .map_or(0, |formation| formation.roles.len());
        self.cycle_by(panes, forward, count);
    }

    fn review(&self) -> Result<Intent, DraftError> {
        let formation = self.formation.as_ref().ok_or(DraftError::Inputs)?;
        let name = &self.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        azami_formation::TeamName::parse(name).map_err(|_| DraftError::Name)?;
        let mut roles = HashSet::new();
        let mut panes = HashSet::new();
        let mut seats = Vec::new();
        for (binding, index) in &self.placements {
            if !roles.insert(*index) || !panes.insert((&binding.node, &binding.pane)) {
                return Err(DraftError::Conflict);
            }
            seats.push(Placement {
                role: formation.roles[*index].id.0.clone(),
                member: format!("member-{}", index + 1),
                binding: binding.clone(),
            });
        }
        if seats
            .iter()
            .all(|seat| seat.role != formation.coordinator.0)
        {
            return Err(DraftError::Coordinator);
        }
        seats.sort_by_key(|seat| {
            formation
                .roles
                .iter()
                .position(|role| role.id.0 == seat.role)
        });
        Ok(Intent {
            formation: formation.clone(),
            formation_toml: self.source.clone(),
            name: name.clone(),
            seats,
            communication: String::new(),
        })
    }
}

fn observations(view: ReadPickerViewResponse) -> Vec<Pane> {
    view.panes
        .into_iter()
        .filter_map(|entry| {
            let pane = entry.pane.as_option()?;
            let usable_revision = entry.binding_revision.filter(|revision| {
                entry.freshness == ObservationFreshness::Current && !revision.is_empty()
            });
            let binding = match (pane.session.as_option(), usable_revision) {
                (Some(session), Some(revision)) if !session.session_id.is_empty() => {
                    Some(Binding {
                        node: entry.node_id.clone(),
                        pane: pane.pane_id.clone(),
                        session: session.session_id.clone(),
                        revision,
                        window_id: None,
                    })
                }
                (None, Some(revision)) => {
                    pane.window_id
                        .as_ref()
                        .filter(|id| !id.is_empty())
                        .map(|id| Binding {
                            node: entry.node_id.clone(),
                            pane: pane.pane_id.clone(),
                            session: String::new(),
                            revision,
                            window_id: Some(id.clone()),
                        })
                }
                _ => None,
            };
            let state = if binding
                .as_ref()
                .is_some_and(|binding| !binding.session.is_empty())
            {
                PaneState::Ready
            } else if entry.freshness == ObservationFreshness::Stale {
                PaneState::Stale
            } else if entry.freshness == ObservationFreshness::Current
                && (binding.is_some()
                    || entry
                        .seating_issue
                        .as_option()
                        .is_some_and(|issue| issue.reason == SeatingIssueReason::IdentityPending))
            {
                PaneState::Pending
            } else {
                PaneState::Unavailable
            };
            Some(Pane {
                node: entry.node_id,
                id: pane.pane_id.clone(),
                label: pane.label.clone().unwrap_or_default(),
                state,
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
                agent: pane.session.as_option().and_then(|session| {
                    match session.agent_runtime_id.as_deref() {
                        Some("claude-code") => Some(PickerAgent::Claude),
                        Some("codex") => Some(PickerAgent::Codex),
                        _ => None,
                    }
                }),
                group: None,
                place: Place::Nearby,
                source: false,
            })
        })
        .collect()
}

#[derive(Default)]
struct Settings {
    endpoint: Option<String>,
    endpoint_source: Option<String>,
    language_source: Option<String>,
}

fn public_settings() -> Result<Settings, Failure> {
    let configuration = super::LocalWorkerConfiguration::load()?;
    let settings = configuration.resolve()?;
    let public = settings.explain();
    let source = |key| {
        public.settings.get(key).map(|setting| {
            let source = &setting.source;
            source
                .path
                .as_deref()
                .or(source.identifier.as_deref())
                .unwrap_or(source.kind.as_str())
                .to_owned()
        })
    };
    let endpoint = public
        .settings
        .get("server_url")
        .and_then(|setting| match &setting.value {
            PublicValue::Text(value) => Some(value.to_string()),
            _ => None,
        });
    Ok(Settings {
        endpoint,
        endpoint_source: source("server_url"),
        language_source: source("lang"),
    })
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

type Teams = Directory<ActiveTeam, ReadRunStatusResponse>;
type TeamPage = (bool, Result<ListActiveTeamsResponse, &'static str>);

struct Popup {
    language: Language,
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Intent>,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Result<Settings, Failure>,
    client: OnceCell<Result<Client, &'static str>>,
    message: Option<&'static str>,
    pane_message: Option<&'static str>,
    pane_load: Option<PaneLoad>,
    pane_data: PaneData,
    pane_refresh_interrupted: bool,
    team_load: Option<Pending<TeamPage>>,
    origin: PickerOrigin,
    place: Place,
    seats: Vec<azami_client::DiscoveredMemberSeat>,
    team: Option<seats::Team>,
    addition: Option<seats::Addition>,
    addition_result: Option<(seats::Addition, Option<String>)>,
    closure: Option<Closure>,
    review_scroll: usize,
    team_index: usize,
    enrolled: Option<Arc<Enrolled>>,
    outcome: Option<Outcome>,
    open_shortcuts: Option<Vec<String>>,
    directory: Option<PathBuf>,
}

enum Closure {
    Review(Box<seats::ClosureReview>),
    Unavailable,
    Finished(Box<azami_client::EndRunResponse>),
    Refused(String),
    Unknown(String),
}

impl Popup {
    fn start(settings: Result<Settings, Failure>) -> Self {
        Self {
            language: Language::English,
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            panes: Vec::new(),
            teams: Teams::default(),
            settings,
            client: OnceCell::new(),
            message: None,
            pane_message: None,
            pane_load: None,
            pane_data: PaneData::default(),
            pane_refresh_interrupted: false,
            team_load: None,
            origin: PickerOrigin::default(),
            place: Place::Nearby,
            seats: Vec::new(),
            team: None,
            addition: None,
            addition_result: None,
            closure: None,
            review_scroll: 0,
            team_index: 0,
            enrolled: None,
            outcome: None,
            open_shortcuts: Some(Vec::new()),
            directory: None,
        }
    }

    fn focus_place(&mut self) {
        self.draft.focus = panes::focus_place(&self.panes, self.place);
    }

    fn read_panes(&mut self) {
        self.pane_refresh_interrupted = false;
        self.pane_message = Some("herdr-picker-loading");
        self.pane_data = PaneData::default();
        self.seats.clear();
        self.team = None;
        self.enrolled = None;
        let origin = self.origin.clone();
        let team_index = self.team_index;
        self.pane_load = Some(PaneLoad::start(|send| async move {
            let message = PaneReader::load(origin, team_index, &send).await;
            let _ = send.send(PaneUpdate::Finished(message));
        }));
    }

    fn loading(&self) -> bool {
        self.pane_load.is_some()
    }

    fn update_panes(&mut self, update: PaneUpdate) {
        match update {
            PaneUpdate::Windows(windows, verified) => {
                self.pane_data.windows = windows;
                self.pane_data.verified = verified;
            }
            PaneUpdate::Enrolled(enrolled) => self.enrolled = Some(enrolled),
            PaneUpdate::Panes(panes) => self.pane_data.server_panes = panes,
            PaneUpdate::Seats(seats) => {
                self.seats = seats;
                self.team_index = self.team_index.min(self.seats.len().saturating_sub(1));
                return;
            }
            PaneUpdate::Team(team) => self.team = Some(*team),
            PaneUpdate::Revision(revision) => {
                if let Some(team) = &mut self.team {
                    team.set_revision(revision);
                }
                return;
            }
            PaneUpdate::Finished(message) => {
                self.pane_load = None;
                self.pane_message = message.or_else(|| {
                    self.pane_data
                        .windows
                        .iter()
                        .any(|window| window.repo_unverified)
                        .then_some("herdr-picker-repo-unverified-help")
                });
            }
        }
        self.refresh_displayed_panes();
    }

    fn refresh_displayed_panes(&mut self) {
        let node = self.enrolled.as_deref().map(Enrolled::node);
        let previous = self
            .panes
            .get(self.draft.focus)
            .map(|pane| (pane.node.clone(), pane.id.clone(), pane.place));
        let fallback = self
            .team
            .as_ref()
            .and_then(|team| team.status.member_overview.as_option())
            .into_iter()
            .flat_map(|overview| &overview.members)
            .filter_map(|member| {
                let seat = member.seat.as_option()?;
                Some(panes::UnobservedSeat {
                    node: &seat.node_id,
                    id: &seat.pane_id,
                    details: || {
                        let label = azami_message::formation::member_label(&member.member_id);
                        let activity = Activity::observed(
                            member
                                .observation
                                .as_option()
                                .filter(|observation| {
                                    observation.available && observation.continuity != "stale"
                                })
                                .and_then(|observation| observation.activity.as_deref()),
                        );
                        (label, activity)
                    },
                })
            });
        self.panes = self.pane_data.displayed(
            node,
            self.enrolled
                .as_deref()
                .map(Enrolled::pane)
                .or(self.origin.pane.as_deref()),
            fallback,
        );
        if !self.loading() && self.draft.reconcile(&self.panes) {
            self.review = None;
            if self.pane_message.is_none() {
                self.message = Some("herdr-picker-changed");
            }
        }
        self.draft.focus = panes::restore_focus(&self.panes, self.place, previous);
    }

    async fn confirm_addition(&mut self) {
        let (Some(team), Some(enrolled), Some(addition)) =
            (&self.team, &self.enrolled, &mut self.addition)
        else {
            return;
        };
        let (actor, _) = team.source();
        addition.failure = None;
        let result = seating::confirm(
            addition.attempted,
            async || team.recorded(addition).await,
            async || {
                recheck_local_seats(
                    self.origin.pane.as_deref(),
                    enrolled.node(),
                    addition.rows.iter().map(|row| &row.binding),
                    "herdr-picker-add-changed",
                )
                .await
            },
            async || team.confirm(addition).await,
        )
        .await;
        match result {
            Ok(notice) => {
                if let Some(mut addition) = self.addition.take() {
                    addition.attempted = true;
                    self.addition_result = Some((addition, notice));
                }
            }
            Err(ConfirmationError::Lookup(error)) => {
                addition.failure = Some(error);
                self.message = Some("herdr-picker-add-unknown");
            }
            Err(ConfirmationError::Targets(message)) => {
                if addition.attempted {
                    addition.failure = Some(
                        addition
                            .recovery(actor)
                            .failure(azami_client::ClientError::OutcomeUnknown),
                    );
                    self.message = Some("herdr-picker-add-unknown");
                } else {
                    self.addition = None;
                    self.message = Some(message);
                }
            }
            Err(ConfirmationError::Apply(Failure::MemberConnection(error))) => {
                addition.attempted = true;
                self.message = Some(match error {
                    azami_client::ClientError::OutcomeUnknown
                    | azami_client::ClientError::DeadlineExceeded
                    | azami_client::ClientError::Unavailable
                    | azami_client::ClientError::ServerErrorUnknown => "herdr-picker-add-unknown",
                    _ => create::refusal(error),
                });
                addition.failure = Some(addition.recovery(actor).failure(error));
            }
            Err(ConfirmationError::Apply(error @ Failure::SeatingWindowOccupied { .. })) => {
                addition.attempted = true;
                self.message = None;
                addition.failure = Some(error);
            }
            Err(ConfirmationError::Apply(error)) => {
                addition.attempted = true;
                self.message = Some("herdr-picker-source-unavailable");
                addition.failure = Some(error);
            }
        }
    }

    async fn review_closure(&mut self) {
        if let (Some(team), Some(enrolled)) = (&self.team, &self.enrolled)
            && team.is_coordinator()
        {
            self.review_scroll = 0;
            self.closure = Some(
                team.review_closure(enrolled)
                    .await
                    .map_or(Closure::Unavailable, |review| {
                        Closure::Review(Box::new(review))
                    }),
            );
        }
    }

    async fn confirm_closure(&mut self) {
        let (Some(team), Some(Closure::Review(review))) = (&self.team, &self.closure) else {
            return;
        };
        if !review.can_close() {
            return;
        }
        self.review_scroll = 0;
        self.closure = Some(match team.close(review, self.language).await {
            Ok(reply) => Closure::Finished(Box::new(reply)),
            Err(error) if error.report().code == "client_outcome_unknown" => {
                Closure::Unknown(format!(
                    "azami team close {} --command-id={}",
                    azami_cli::quote_shell_word(&review.status.run_id),
                    azami_cli::quote_shell_word(&review.command),
                ))
            }
            Err(error) => {
                let failure = error.terminal_report(self.language);
                if failure.code == "closure_seats_changed" {
                    if let Some(enrolled) = &self.enrolled
                        && let Some(mut fresh) = team.review_closure(enrolled).await
                    {
                        fresh.seats_changed = true;
                        Closure::Review(Box::new(fresh))
                    } else {
                        Closure::Refused(failure.message)
                    }
                } else {
                    Closure::Refused(failure.message)
                }
            }
        });
    }

    fn node_client(&self) -> &Result<Client, &'static str> {
        self.client.get_or_init(|| {
            (|| {
                let configuration = super::LocalWorkerConfiguration::load()?;
                let settings = configuration.resolve()?;
                let origin = settings
                    .server_url
                    .as_ref()
                    .ok_or(Failure::MissingFormationServerOrigin)?;
                super::enrolled_worker_client(
                    origin.value.as_str(),
                    settings.unary_deadline_ms.value.get(),
                )
            })()
            .map_err(|error| node_setup_message(error, self.settings.is_ok()))
        })
    }

    fn read_teams(&mut self, more: bool) {
        let client = match self.node_client().clone() {
            Ok(client) => client,
            Err(error) => {
                self.message = Some(error);
                return;
            }
        };
        let page_token = if more {
            if self.teams.next.is_empty() {
                return;
            }
            self.teams.next.clone()
        } else {
            String::new()
        };
        let origin = self.origin.clone();
        self.team_load = Some(Box::pin(async move {
            let result = read_node_view(
                &origin,
                &client,
                ReadPickerViewRequest {
                    enrolled_team_directory: Some(ListActiveTeamsRequest {
                        page_token,
                        ..Default::default()
                    })
                    .into(),
                    ..Default::default()
                },
            )
            .await
            .and_then(|view| {
                view.enrolled_team_directory
                    .into_option()
                    .ok_or("herdr-picker-incompatible")
            });
            (more, result)
        }));
    }

    fn finish_teams(&mut self, (more, result): TeamPage) {
        self.team_load = None;
        match result {
            Ok(page) => self
                .teams
                .apply_page(more, page.teams, page.next_page_token, |row| &row.team_id),
            Err(error) => {
                self.teams = Teams::default();
                if self.tab == Tab::Teams {
                    self.message = Some(error);
                }
            }
        }
    }

    async fn read_team(&mut self) {
        self.teams.detail = None;
        if let (Ok(client), Some(row)) = (self.node_client(), self.teams.rows.get(self.teams.focus))
        {
            match read_node_view(
                &self.origin,
                client,
                ReadPickerViewRequest {
                    enrolled_team_status: Some(ReadRunStatusRequest {
                        run_id: row.team_id.clone(),
                        ..Default::default()
                    })
                    .into(),
                    ..Default::default()
                },
            )
            .await
            .and_then(|view| {
                view.enrolled_team_status
                    .into_option()
                    .ok_or("herdr-picker-incompatible")
            }) {
                Ok(detail) if detail.team_id == row.team_id => {
                    let mut members = Vec::new();
                    let mut vacant_role_ids = Vec::new();
                    for role in detail.roles {
                        if let Some(member_id) = role.member_id {
                            members.push(azami_client::RunMemberStatus {
                                member_id,
                                role_id: role.role_id,
                                is_coordinator: Some(role.coordinator),
                                ..Default::default()
                            });
                        } else {
                            vacant_role_ids.push(role.role_id);
                        }
                    }
                    self.teams.detail = Some(ReadRunStatusResponse {
                        run_id: detail.team_id,
                        team_name: Some(detail.team_name),
                        seated_roles: members.len() as u64,
                        vacant_role_ids,
                        member_overview: Some(azami_client::RunMemberOverview {
                            members,
                            ..Default::default()
                        })
                        .into(),
                        ..Default::default()
                    });
                }
                Ok(_) => self.message = Some("herdr-picker-read-error"),
                Err(error) => self.message = Some(error),
            }
        }
    }

    fn review_intent(&self) -> Result<Intent, DraftError> {
        if self.draft.formation.is_some() {
            return self.draft.review();
        }
        let name = &self.draft.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        let team_name = azami_formation::TeamName::parse(name).map_err(|_| DraftError::Name)?;
        let formation_toml = azami_cli::default_team_formation(&team_name);
        let binding = self
            .panes
            .iter()
            .find(|pane| pane.source)
            .and_then(|pane| pane.binding.clone())
            .ok_or(DraftError::Source)?;
        let formation =
            FormationDefinition::from_toml(&formation_toml).map_err(|_| DraftError::Name)?;
        let seat = Placement {
            role: formation.coordinator.0.clone(),
            member: "member-1".into(),
            binding,
        };
        Ok(Intent {
            formation,
            formation_toml,
            name: name.clone(),
            seats: vec![seat],
            communication: String::new(),
        })
    }

    fn begin_review(&mut self) {
        match self.review_intent() {
            Ok(mut intent) => {
                if let Some(enrolled) = &self.enrolled
                    && !intent.seats.iter().any(|seat| {
                        seat.role == intent.formation.coordinator.0
                            && enrolled.is_source(&seat.binding)
                    })
                {
                    self.message = Some("herdr-picker-coordinator-local");
                    return;
                }
                intent.communication = azami_cli::formation_communication_tag(
                    self.directory.as_deref(),
                    self.language,
                );
                self.review = Some(intent);
            }
            Err(error) => {
                self.message = Some(match error {
                    DraftError::Inputs => "herdr-picker-required",
                    DraftError::Name => "herdr-picker-name-invalid",
                    DraftError::Conflict => "herdr-picker-conflict",
                    DraftError::Coordinator => "herdr-picker-coordinator-required",
                    DraftError::Source => "herdr-picker-source-unavailable",
                });
            }
        }
    }

    async fn confirm_create(&mut self) {
        let Some(enrolled) = &self.enrolled else {
            self.message = Some("herdr-picker-create-connect");
            return;
        };
        let Some(intent) = self.review.take() else {
            return;
        };
        if let Err(message) = recheck_local_seats(
            self.origin.pane.as_deref(),
            enrolled.node(),
            intent.seats.iter().map(|seat| &seat.binding),
            "herdr-picker-create-changed",
        )
        .await
        {
            self.message = Some(message);
            return;
        }
        match enrolled.confirm(intent).await {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(error) => self.message = Some(create::refusal(error)),
        }
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.message = None;
        let panel = if let Some(closure) = &self.closure {
            Panel::Close {
                refreshable: !matches!(closure, Closure::Finished(..) | Closure::Unknown(_)),
            }
        } else if self.outcome.is_some() {
            Panel::Created
        } else if self.addition_result.is_some() {
            Panel::Added
        } else if self.addition.is_some() {
            Panel::AddReview
        } else if self.review.is_some() {
            Panel::CreateReview
        } else {
            Panel::Windows
        };
        let controls = Controls {
            tab: self.tab,
            panel,
            loading: self.loading(),
            seated: !self.seats.is_empty(),
            multiple_seats: self.seats.len() > 1,
            dismissible: self.closure.is_some()
                || self
                    .addition
                    .as_ref()
                    .is_some_and(|addition| !addition.attempted)
                || self.review.is_some(),
        };
        match controls.action(key, &mut self.edit) {
            Action::None => {}
            Action::Quit => return false,
            Action::Dismiss => {
                if self.closure.take().is_none() {
                    if self
                        .addition
                        .as_ref()
                        .is_some_and(|addition| !addition.attempted)
                    {
                        self.addition = None;
                    } else {
                        self.review = None;
                    }
                }
            }
            Action::Switch(tab) => {
                self.closure = None;
                if self.pane_load.take().is_some() {
                    self.pane_refresh_interrupted = true;
                }
                self.tab = tab;
                if tab == Tab::Picker && self.pane_refresh_interrupted {
                    self.read_panes();
                }
                if tab == Tab::Teams && !self.teams.loaded && self.team_load.is_none() {
                    self.read_teams(false);
                }
            }
            Action::Apply(edit) => match edit.field {
                Edit::File if edit.value.is_empty() => self.draft.clear_file(),
                Edit::File => {
                    let path = self.directory.as_ref().map_or_else(
                        || PathBuf::from(&edit.value),
                        |directory| directory.join(&edit.value),
                    );
                    let old = std::mem::replace(
                        &mut self.draft.path,
                        path.to_string_lossy().into_owned(),
                    );
                    if self.draft.load().is_err() {
                        self.draft.path = old;
                        self.message = Some("herdr-picker-file-error");
                    }
                }
                Edit::Name => self.draft.name = edit.value,
                Edit::NewRole => {
                    if let (Some(team), Some(pane)) =
                        (&mut self.team, self.panes.get(self.draft.focus))
                        && !team.set_new_role(pane, &edit.value)
                    {
                        self.message = Some("herdr-picker-add-role-invalid");
                    }
                }
            },
            Action::Edit(field) => {
                let value = match field {
                    Edit::File if self.draft.path.is_empty() => self
                        .directory
                        .as_deref()
                        .and_then(|path| path.to_str())
                        .map(|path| format!("{path}/"))
                        .unwrap_or_default(),
                    Edit::File => self.draft.path.clone(),
                    Edit::Name => self.draft.name.clone(),
                    Edit::NewRole => {
                        if !self
                            .team
                            .as_ref()
                            .zip(self.panes.get(self.draft.focus))
                            .is_some_and(|(team, pane)| team.can_name_role(pane))
                        {
                            return true;
                        }
                        String::new()
                    }
                };
                self.edit = Some(Editing { field, value });
            }
            Action::CloseReview => self.review_closure().await,
            Action::ConfirmClose => self.confirm_closure().await,
            Action::LookupCreate => {
                if let (Some(outcome), Some(enrolled)) = (self.outcome.take(), &self.enrolled) {
                    let lookup = match &outcome {
                        Outcome::Created { lookup, .. } | Outcome::Unknown(lookup) => lookup,
                    };
                    let found = enrolled.lookup(lookup).await;
                    self.outcome = Some(match (found, outcome) {
                        (
                            Some(result),
                            Outcome::Created { lookup, .. } | Outcome::Unknown(lookup),
                        ) => Outcome::Created { result, lookup },
                        (None, known) => known,
                    });
                }
            }
            Action::RefreshAddition => {
                if let (Some(team), Some((addition, status))) =
                    (&self.team, &mut self.addition_result)
                    && let Ok(notice) = team.confirm(addition).await
                {
                    *status = notice;
                }
            }
            Action::ConfirmAddition => self.confirm_addition().await,
            Action::ConfirmCreate => self.confirm_create().await,
            Action::Scroll(forward) => {
                self.review_scroll = if forward {
                    self.review_scroll.saturating_add(1)
                } else {
                    self.review_scroll.saturating_sub(1)
                };
            }
            Action::RefreshPanes => self.read_panes(),
            Action::SwitchPlace => {
                self.place = self.place.next();
                self.focus_place();
            }
            Action::MovePane(forward) => {
                self.draft.focus =
                    panes::move_focus(&self.panes, self.place, self.draft.focus, forward);
            }
            Action::NextSeat => {
                self.team_index = (self.team_index + 1) % self.seats.len();
                self.read_panes();
            }
            Action::SelectRole => {
                if let (Some(team), Some(pane)) = (&mut self.team, self.panes.get(self.draft.focus))
                    && team.toggle(pane)
                {
                    self.edit = Some(Editing {
                        field: Edit::NewRole,
                        value: String::new(),
                    });
                }
            }
            Action::CycleRole(forward) => {
                if self.seats.is_empty() {
                    self.draft.cycle(&self.panes, forward);
                } else if let (Some(team), Some(pane)) =
                    (&mut self.team, self.panes.get(self.draft.focus))
                {
                    team.cycle(pane, forward);
                }
            }
            Action::ReviewCreate => {
                self.review_scroll = 0;
                self.begin_review();
            }
            Action::ReviewAddition => {
                self.review_scroll = 0;
                self.addition = self
                    .team
                    .as_ref()
                    .and_then(|team| team.review(&self.panes, self.language));
            }
            Action::MoveTeam(forward) => self.teams.move_focus(forward),
            Action::ReadTeam => self.read_team().await,
            Action::ReadTeams(more) => self.read_teams(more),
        }
        true
    }
}

enum PaneUpdate {
    Windows(Vec<PickerWindow>, bool),
    Enrolled(Arc<Enrolled>),
    Panes(Vec<Pane>),
    Seats(Vec<azami_client::DiscoveredMemberSeat>),
    Team(Box<seats::Team>),
    Revision(String),
    Finished(Option<&'static str>),
}

type PaneLoad = Updates<PaneUpdate>;

struct PaneReader;

impl PaneReader {
    async fn load(
        origin: PickerOrigin,
        team_index: usize,
        send: &mpsc::UnboundedSender<PaneUpdate>,
    ) -> Option<&'static str> {
        use crate::MemberConfiguration;
        use azami_plugin::TargetId;

        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        let Some(source) = origin.pane.clone() else {
            return Some("herdr-picker-create-window");
        };
        let Ok(configuration) = MemberConfiguration::for_pane(TargetId(source.clone())) else {
            return Some("herdr-picker-create-connect");
        };
        let Ok(settings) = configuration.resolve() else {
            return Some("herdr-picker-create-connect");
        };
        let Ok(host) = picker_host() else {
            return Some("herdr-picker-create-connect");
        };
        let snapshot = match origin
            .snapshot(&host, deadline, |windows| {
                let _ = send.send(PaneUpdate::Windows(windows, false));
            })
            .await
        {
            Ok(snapshot) => snapshot,
            Err(error) => return Some(error.diagnostic()),
        };
        let session = snapshot.source_session().cloned();
        let (publish_targets, targets) = tokio::sync::oneshot::channel::<Vec<_>>();
        let (_, message) = tokio::join!(
            async {
                let mut windows = snapshot.windows(deadline).await;
                if let Ok(resolved) = targets.await {
                    adopt_window_targets(&mut windows, &resolved);
                    let _ = send.send(PaneUpdate::Windows(windows, true));
                }
            },
            async {
                let resolved =
                    match timeout_at(deadline, super::composition::adapter_targets(Vec::new()))
                        .await
                    {
                        Ok(Ok(resolved)) => resolved,
                        Ok(Err(_)) => return Some(reads::SOURCE_OBSERVATION),
                        Err(_) => return Some(READ_TIMEOUT),
                    };
                let source_target = resolved
                    .iter()
                    .find(|target| target.source == source)
                    .cloned();
                let _ = publish_targets.send(resolved);
                Self::load_server(
                    (session, source_target),
                    &settings,
                    team_index,
                    deadline,
                    send,
                )
                .await
            },
        );
        message
    }

    async fn load_server(
        (session, target): (
            Option<azami_plugin::SessionId>,
            Option<azami_worker::target_resolution::Target>,
        ),
        settings: &azami_config::ResolvedSettings<'_>,
        team_index: usize,
        deadline: Instant,
        send: &mpsc::UnboundedSender<PaneUpdate>,
    ) -> Option<&'static str> {
        let Some(target) = target.filter(|target| {
            session
                .as_ref()
                .is_some_and(|session| Some(session.0.as_str()) == target.source_session.as_deref())
        }) else {
            return Some(reads::SOURCE_OBSERVATION);
        };
        let Some(session) = target.session.clone().map(azami_plugin::SessionId) else {
            return Some(reads::SOURCE_OBSERVATION);
        };
        let source = target.target.clone();
        let host = super::composition::ResolvedAdapterMember::new(target);
        let enrolled = match Enrolled::new(source, &session, host, settings) {
            Ok(enrolled) => enrolled,
            Err(error) => return Some(picker_connection_error(&error)),
        };
        let panes = async {
            let inspected = match timeout_at(deadline, enrolled.clone().inspect()).await {
                Ok(Ok(inspected)) => Arc::new(inspected),
                Ok(Err(error)) => return Err(picker_connection_error(&error)),
                Err(_) => return Err(READ_TIMEOUT),
            };
            let _ = send.send(PaneUpdate::Enrolled(Arc::clone(&inspected)));
            match timeout_at(deadline, enrolled.panes()).await {
                Ok(Ok(view)) => {
                    let panes = observations(view);
                    let vacant_source = panes
                        .iter()
                        .filter_map(|pane| pane.binding.as_ref())
                        .any(|binding| inspected.is_source(binding));
                    let _ = send.send(PaneUpdate::Panes(panes));
                    Ok(vacant_source)
                }
                Ok(Err(azami_client::ClientError::DeadlineExceeded)) | Err(_) => Err(READ_TIMEOUT),
                Ok(Err(azami_client::ClientError::MemberBinding(
                    azami_client::MemberBindingFailure::ObservationMissing
                    | azami_client::MemberBindingFailure::ObservationUnavailable(_),
                ))) => Err(reads::SOURCE_OBSERVATION),
                Ok(Err(error)) => Err(create::refusal(error)),
            }
        };
        let team = async {
            let Some(origin) = enrolled.member_binding(settings) else {
                return Err("herdr-picker-create-connect");
            };
            match timeout_at(deadline, enrolled.statuses(&origin, deadline)).await {
                Err(_) => Err(READ_TIMEOUT),

                Ok(Ok(Some(statuses))) => {
                    let (seats, team) = seats::Team::from_statuses(statuses, &origin, team_index);
                    let _ = send.send(PaneUpdate::Seats(seats));
                    Self::publish_team(&enrolled, settings, team, deadline, send).await
                }
                Ok(Ok(None)) => {
                    Self::load_legacy_team(&enrolled, settings, team_index, deadline, send).await
                }
                Ok(Err(error))
                    if matches!(
                        &error,
                        Failure::MemberConnection(error) if error.code() == "member_pane_unseated"
                    ) =>
                {
                    Err("herdr-picker-source-unavailable")
                }
                Ok(Err(error)) => Err(picker_connection_error(&error)),
            }
        };
        reads::finish_pane_read(panes, team, READ_TIMEOUT).await
    }

    async fn load_legacy_team(
        enrolled: &Enrolled,
        settings: &azami_config::ResolvedSettings<'_>,
        team_index: usize,
        deadline: Instant,
        send: &mpsc::UnboundedSender<PaneUpdate>,
    ) -> Result<(), &'static str> {
        let seats = match timeout_at(deadline, enrolled.seats()).await {
            Ok(Ok(seats)) if !seats.is_empty() => seats,
            Err(_)
            | Ok(Err(
                azami_worker::MemberCredentialExchangeError::ObservationTimedOut
                | azami_worker::MemberCredentialExchangeError::Client(
                    azami_client::ClientError::DeadlineExceeded,
                ),
            )) => return Err(READ_TIMEOUT),
            _ => return Err("herdr-picker-source-unavailable"),
        };
        let selected = seats[team_index.min(seats.len() - 1)].clone();
        let _ = send.send(PaneUpdate::Seats(seats));
        let (team, timed_out) = seats::Team::read(enrolled, settings, &selected, deadline).await?;
        if let Some(team) = team {
            let _ = send.send(PaneUpdate::Team(Box::new(team)));
        }
        if timed_out { Err(READ_TIMEOUT) } else { Ok(()) }
    }

    async fn publish_team(
        enrolled: &Enrolled,
        settings: &azami_config::ResolvedSettings<'_>,
        team: Option<seats::Team>,
        deadline: Instant,
        send: &mpsc::UnboundedSender<PaneUpdate>,
    ) -> Result<(), &'static str> {
        let Some(team) = team else {
            return Ok(());
        };
        let needs_revision = team.needs_revision();
        let (actor, origin) = team.source();
        let actor = actor.clone();
        let origin = origin.clone();
        let _ = send.send(PaneUpdate::Team(Box::new(team)));
        if needs_revision
            && let Some(revision) =
                seats::Team::read_revision(enrolled, settings, &actor, &origin, deadline).await?
        {
            let _ = send.send(PaneUpdate::Revision(revision));
        }
        Ok(())
    }
}

fn picker_host() -> Result<azami_plugin_herdr::HerdrWorkerHost, &'static str> {
    let socket =
        super::composition::active_terminal_endpoint().ok_or("herdr-picker-create-connect")?;
    azami_plugin_herdr::picker::host(socket).map(crate::configure_herdr_host)
}

async fn recheck_local_seats<'a>(
    source: Option<&str>,
    node: &str,
    selected: impl Iterator<Item = &'a Binding>,
    changed: &'static str,
) -> Result<(), &'static str> {
    source.ok_or("herdr-picker-create-window")?;
    let mut local = selected.filter(|binding| binding.node == node).peekable();
    if local.peek().is_none() {
        return Ok(());
    }
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    let targets = timeout_at(deadline, super::composition::adapter_targets(Vec::new()))
        .await
        .map_err(|_| READ_TIMEOUT)?
        .map_err(|_| reads::SOURCE_OBSERVATION)?;
    let seats = local
        .map(|binding| {
            let target = targets
                .iter()
                .find(|target| {
                    target.target == binding.pane
                        && target.session.as_deref().unwrap_or_default() == binding.session
                        && binding
                            .window_id
                            .as_ref()
                            .is_none_or(|window| target.window.as_ref() == Some(window))
                })
                .ok_or(changed)?;
            Ok::<_, &'static str>(azami_plugin_herdr::picker::SelectedSeat {
                pane: &target.source,
                session: target.source_session.as_deref().unwrap_or_default(),
                window: target.source_window.as_deref(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    match azami_plugin_herdr::picker::selected_sessions_match(&picker_host()?, &seats, deadline)
        .await
    {
        Ok(true) => Ok(()),
        Ok(false) => Err(changed),
        Err(error) => Err(error.diagnostic()),
    }
}

fn adopt_window_targets(
    windows: &mut [azami_plugin_herdr::picker::PickerWindow],
    targets: &[azami_worker::target_resolution::Target],
) {
    for window in windows {
        let Some(target) = targets.iter().find(|target| {
            target.source == window.id
                && target.source_session.as_deref()
                    == window.session.as_ref().map(|session| session.0.as_str())
                && target.source_window == window.window_id
        }) else {
            window.session = None;
            window.window_id = None;
            continue;
        };
        window.id.clone_from(&target.target);
        window.session = target.session.clone().map(azami_plugin::SessionId);
        window.window_id.clone_from(&target.window);
    }
}

const READ_TIMEOUT: &str = "herdr-picker-read-timeout";

async fn read_node_view(
    origin: &PickerOrigin,
    client: &Client,
    mut request: ReadPickerViewRequest,
) -> Result<ReadPickerViewResponse, &'static str> {
    let source = origin.pane.as_deref().ok_or("herdr-picker-create-window")?;
    let configuration =
        super::LocalWorkerConfiguration::load().map_err(|_| "herdr-picker-create-connect")?;
    let settings = configuration
        .resolve()
        .map_err(|_| "herdr-picker-create-connect")?;
    if settings
        .server_url
        .as_ref()
        .and_then(|origin| origin.value.as_str().parse().ok())
        .as_ref()
        != Some(client.origin())
    {
        return Err("herdr-picker-node-endpoint");
    }
    let host = picker_host()?;
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    origin
        .read_from_source(&host, deadline, async |session| {
            let target = timeout_at(
                deadline,
                super::composition::adapter_targets(vec![source.to_owned()]),
            )
            .await
            .map_err(|_| READ_TIMEOUT)?
            .map_err(|_| reads::SOURCE_OBSERVATION)?
            .into_iter()
            .find(|target| {
                target.source == source && target.source_session.as_ref() == Some(&session.0)
            })
            .ok_or(reads::SOURCE_OBSERVATION)?;
            let adopted = target.session.as_deref().ok_or(reads::SOURCE_OBSERVATION)?;
            request.worker_create = Some(
                azami_cli::enrolled_create_source((&target.target, adopted), &())
                    .map_err(|_| "herdr-picker-create-connect")?,
            )
            .into();
            timeout_at(deadline, client.read_picker_view(request))
                .await
                .map_err(|_| READ_TIMEOUT)?
                .map_err(|error| read_error(&error))
        })
        .await
}

fn picker_connection_error(error: &Failure) -> &'static str {
    match error {
        Failure::MemberConnection(azami_client::ClientError::DeadlineExceeded)
        | Failure::MemberPreparationTimedOut { .. } => READ_TIMEOUT,
        _ => "herdr-picker-create-connect",
    }
}

fn read_error(error: &azami_client::ClientError) -> &'static str {
    use azami_client::ClientError;
    match error {
        ClientError::DeadlineExceeded => READ_TIMEOUT,
        ClientError::ProtocolIncompatible => "herdr-picker-incompatible",
        ClientError::AuthenticationFailed
        | ClientError::RemoteAuthenticationRejected
        | ClientError::MemberCredentialRejected => "herdr-picker-denied",
        ClientError::RunRejected(_) if error.exit_code() == 6 => "herdr-picker-denied",
        _ => "herdr-picker-read-error",
    }
}

pub(super) async fn run(language: Language, json: bool) -> Result<(), Failure> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::InvalidArguments);
    }
    super::capture_config_environment(|xdg, home| {
        let local = azami_cli::LocalConfig::load(xdg.as_deref(), home.as_deref())
            .map_err(|_| Failure::InvalidArguments)?;
        if super::composition::approved_terminal(&local, home.as_deref(), xdg.as_deref()).is_none()
        {
            return Err(Failure::PluginUnavailable { id: "herdr".into() });
        }
        Ok(())
    })?;
    let catalog = product_catalog(language).map_err(|_| Failure::InvalidArguments)?;
    let settings = public_settings();
    let mut popup = Popup::start(settings);
    popup.open_shortcuts = azami_plugin_herdr::picker::open_shortcuts();
    popup.language = language;
    popup.origin = PickerOrigin::capture();
    popup.directory = popup.origin.directory().map(Path::to_path_buf);
    if let Some(directory) = &popup.directory {
        popup.draft.path = directory
            .join("formation.toml")
            .to_string_lossy()
            .into_owned();
        if let Err(error) = popup.draft.load() {
            popup.draft.path.clear();
            if error.kind() != io::ErrorKind::NotFound {
                popup.message = Some("herdr-picker-file-error");
            }
        }
    }
    popup.read_panes();
    terminal::run(&mut popup, &catalog, language)
        .await
        .map_err(Failure::OutputFailed)
}

fn label(catalog: &Catalog, key: &str) -> String {
    catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned())
}

fn product_catalog(language: Language) -> Result<Catalog, CatalogError> {
    azami_cli::product_catalog(language)?
        .with_source(azami_plugin_herdr::picker::catalog_source(language.tag()))
}
