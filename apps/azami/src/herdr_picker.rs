//! Host side of the bundled seating picker.

mod create;
#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    io::{self, IsTerminal as _},
};

use azami_cli::{Failure, Language, LocalConfig, product_catalog};
use azami_client::{
    Client, ListActiveTeamsRequest, ObservationFreshness, ReadPickerViewResponse,
    ReadRunStatusRequest, SeatingIssueReason,
};
use azami_config::{Invocation, PublicValue, resolve};
use azami_formation::{FormationDefinition, TeamName};
use azami_plugin::picker::{
    Activity, Context, Formation, Host, Member, Outcome, Pane, PaneState, PaneView, PickerError,
    PickerFuture, Review, Settings, Target, Team, TeamDetail, TeamPage,
};
use serde::Serialize;

use crate::{
    brand_logo::{Background, Layout, Logo, Style, Surface},
    terminal_screen::{Screen, clip, plain, wrap},
};
use create::{Enrolled, Unconfirmed};

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
struct Binding {
    node: String,
    pane: String,
    session: String,
    revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct Placement {
    role: String,
    member: String,
    binding: Binding,
}

#[derive(Debug)]
struct Intent {
    name: String,
    seats: Vec<Placement>,
    formation: String,
}

struct PickerHost {
    settings: Option<Settings>,
    operator: Result<Client, PickerError>,
    teams: HashSet<String>,
    enrolled: Option<Enrolled>,
    targets: HashMap<Target, Binding>,
    reviewed: Option<Intent>,
    pending: Option<Box<Unconfirmed>>,
}

impl Host for PickerHost {
    fn context(&self) -> Context {
        Context {
            settings: self.settings.clone(),
            teams_error: self.operator.as_ref().err().copied(),
        }
    }

    fn panes(&mut self, source: String) -> PickerFuture<'_, PaneView> {
        Box::pin(async move {
            self.targets.clear();
            self.reviewed = None;
            self.enrolled = Enrolled::connect(source).await.ok();
            let panes = match &self.enrolled {
                Some(enrolled) => enrolled
                    .panes()
                    .await
                    .map(|view| {
                        observations(
                            view,
                            |binding| enrolled.is_source(binding),
                            &mut self.targets,
                        )
                    })
                    .map_err(create::refusal),
                None => Err(PickerError::SourceUnavailable),
            };
            PaneView {
                enrolled: self.enrolled.is_some(),
                panes,
            }
        })
    }

    fn teams(&mut self, page: String) -> PickerFuture<'_, Result<TeamPage, PickerError>> {
        Box::pin(async move {
            if page.is_empty() {
                self.teams.clear();
            }
            let client = self.operator.as_ref().map_err(|error| *error)?;
            let response = client
                .list_active_teams(ListActiveTeamsRequest {
                    page_token: page,
                    ..Default::default()
                })
                .await
                .map_err(|error| read_error(&error))?;
            let teams = response
                .teams
                .into_iter()
                .map(|team| {
                    self.teams.insert(team.team_id.clone());
                    Team {
                        id: team.team_id,
                        name: team.team_name,
                    }
                })
                .collect();
            Ok(TeamPage {
                teams,
                next: response.next_page_token,
            })
        })
    }

    fn team(&self, id: String) -> PickerFuture<'_, Result<TeamDetail, PickerError>> {
        Box::pin(async move {
            if !self.teams.contains(&id) {
                return Err(PickerError::ReadFailed);
            }
            let client = self.operator.as_ref().map_err(|error| *error)?;
            let response = client
                .read_run_status(ReadRunStatusRequest {
                    run_id: id.clone(),
                    ..Default::default()
                })
                .await
                .map_err(|error| read_error(&error))?;
            if response.run_id != id {
                return Err(PickerError::ReadFailed);
            }
            let members = response
                .member_overview
                .into_option()
                .into_iter()
                .flat_map(|overview| overview.members)
                .map(|member| {
                    let activity = match member.observation.into_option() {
                        Some(observation) if observation.continuity == "stale" => Activity::Stale,
                        Some(observation) if observation.available => {
                            Activity::Available(observation.activity)
                        }
                        _ => Activity::Unavailable,
                    };
                    Member {
                        role: member.role_id,
                        id: member.member_id,
                        activity,
                    }
                })
                .collect();
            Ok(TeamDetail {
                team: Team {
                    id,
                    name: response.team_name,
                },
                members,
                vacant_roles: response.vacant_role_ids,
            })
        })
    }

    fn formation(&self, source: &str, previous: &str) -> Option<(Formation, bool)> {
        let definition = FormationDefinition::from_toml(source).ok()?;
        let changed = FormationDefinition::from_toml(previous).ok().as_ref() != Some(&definition);
        Some((
            Formation {
                coordinator: definition.coordinator.0,
                roles: definition.roles.into_iter().map(|role| role.id.0).collect(),
            },
            changed,
        ))
    }

    fn preview(
        &mut self,
        name: &str,
        formation: &str,
        seats: &[(Target, usize)],
    ) -> Result<Review, PickerError> {
        if self.pending.is_some() {
            return Err(PickerError::PendingCreate);
        }
        self.reviewed = None;
        let definition =
            FormationDefinition::from_toml(formation).map_err(|_| PickerError::MissingDraft)?;
        if name.is_empty() {
            return Err(PickerError::MissingDraft);
        }
        TeamName::parse(name).map_err(|_| PickerError::InvalidTeamName)?;
        let mut indexed = Vec::new();
        let mut roles = HashSet::new();
        let mut panes = HashSet::new();
        for (target, index) in seats {
            let binding = self
                .targets
                .get(target)
                .ok_or(PickerError::DraftTargetChanged)?;
            let role = definition
                .roles
                .get(*index)
                .ok_or(PickerError::ConflictingSeats)?;
            if !roles.insert(*index) || !panes.insert((&binding.node, &binding.pane)) {
                return Err(PickerError::ConflictingSeats);
            }
            indexed.push((
                *index,
                Placement {
                    role: role.id.0.clone(),
                    member: format!("member-{}", index + 1),
                    binding: binding.clone(),
                },
                target.clone(),
            ));
        }
        let (_, coordinator, _) = indexed
            .iter()
            .find(|(_, seat, _)| seat.role == definition.coordinator.0)
            .ok_or(PickerError::CoordinatorUnassigned)?;
        if let Some(enrolled) = &self.enrolled
            && !enrolled.is_source(&coordinator.binding)
        {
            return Err(PickerError::CoordinatorNotSource);
        }
        indexed.sort_by_key(|(index, _, _)| *index);
        let (seats, reviewed) = indexed
            .into_iter()
            .map(|(_, seat, target)| {
                let reviewed = azami_plugin::picker::Placement {
                    role: seat.role.clone(),
                    binding: target,
                };
                (seat, reviewed)
            })
            .unzip();
        self.reviewed = Some(Intent {
            name: name.into(),
            seats,
            formation: formation.into(),
        });
        Ok(Review {
            name: name.into(),
            seats: reviewed,
        })
    }

    fn apply(&mut self) -> PickerFuture<'_, Result<Outcome, PickerError>> {
        Box::pin(async move {
            if self.pending.is_some() {
                return Err(PickerError::PendingCreate);
            }
            let enrolled = self
                .enrolled
                .as_ref()
                .ok_or(PickerError::SourceUnavailable)?;
            let intent = self.reviewed.take().ok_or(PickerError::MissingDraft)?;
            match enrolled.confirm(intent).await.map_err(create::refusal)? {
                create::Outcome::Created(result) => Ok(Outcome::Created(result)),
                create::Outcome::Unknown(pending) => {
                    let team_id = azami_client::start_run_id(&pending.command);
                    self.pending = Some(pending);
                    Ok(Outcome::Unknown { team_id })
                }
            }
        })
    }

    fn lookup(&mut self) -> PickerFuture<'_, Option<Team>> {
        Box::pin(async move {
            let team = self.pending.as_ref()?.lookup().await?;
            self.pending = None;
            Some(team)
        })
    }
}

fn observations(
    view: ReadPickerViewResponse,
    is_source: impl Fn(&Binding) -> bool,
    targets: &mut HashMap<Target, Binding>,
) -> Vec<Pane> {
    let mut ambiguous = HashSet::new();
    let mut panes: Vec<_> = view
        .panes
        .into_iter()
        .filter_map(|entry| {
            let pane = entry.pane.as_option()?;
            let binding = match (pane.session.as_option(), entry.binding_revision) {
                (Some(session), Some(revision))
                    if entry.freshness == ObservationFreshness::Current
                        && !session.session_id.is_empty()
                        && !revision.is_empty() =>
                {
                    Some(Binding {
                        node: entry.node_id.clone(),
                        pane: pane.pane_id.clone(),
                        session: session.session_id.clone(),
                        revision,
                    })
                }
                _ => None,
            };
            let state = if binding.is_some() {
                PaneState::Ready
            } else if entry.freshness == ObservationFreshness::Stale {
                PaneState::Stale
            } else if entry.freshness == ObservationFreshness::Current
                && entry
                    .seating_issue
                    .as_option()
                    .is_some_and(|issue| issue.reason == SeatingIssueReason::IdentityPending)
            {
                PaneState::Pending
            } else {
                PaneState::Unavailable
            };
            let source = binding.as_ref().is_some_and(&is_source);
            let binding = binding.map(|binding| {
                let target = Target {
                    node: binding.node.clone(),
                    pane: binding.pane.clone(),
                    revision: binding.revision.clone(),
                };
                if targets.insert(target.clone(), binding).is_some() {
                    ambiguous.insert(target.clone());
                }
                target
            });
            Some(Pane {
                node: entry.node_id,
                id: pane.pane_id.clone(),
                label: pane.label.clone().unwrap_or_default(),
                state,
                binding,
                source,
            })
        })
        .collect();
    for pane in &mut panes {
        if let Some(target) = &pane.binding
            && ambiguous.contains(target)
        {
            targets.remove(target);
            pane.binding = None;
            pane.source = false;
            pane.state = PaneState::Unavailable;
        }
    }
    panes
}

fn public_settings() -> Result<Settings, Failure> {
    let (local, environment) = super::capture_config_environment(|xdg, home| {
        LocalConfig::load(xdg.as_deref(), home.as_deref()).map_err(|_| Failure::InvalidArguments)
    })?;
    let settings = resolve(local.inputs(), &environment, &Invocation::default())
        .map_err(|_| Failure::InvalidArguments)?;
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

fn operator_setup_error(error: Failure, settings_readable: bool) -> PickerError {
    match error {
        Failure::MissingFormationServerOrigin => PickerError::MissingServerOrigin,
        Failure::MissingOperatorCredential => PickerError::MissingOperatorCredential,
        Failure::InvalidConfiguration { .. } if settings_readable => {
            PickerError::UnreadableOperatorCredential
        }
        Failure::OperatorConnection(_) => PickerError::OperatorConnectionFailed,
        _ => PickerError::InvalidSettings,
    }
}

fn read_error(error: &azami_client::ClientError) -> PickerError {
    use azami_client::ClientError;
    match error {
        ClientError::ProtocolIncompatible => PickerError::ProtocolIncompatible,
        ClientError::AuthenticationFailed
        | ClientError::RemoteAuthenticationRejected
        | ClientError::MemberCredentialRejected => PickerError::ReadDenied,
        ClientError::RunRejected(_) if error.exit_code() == 6 => PickerError::ReadDenied,
        _ => PickerError::ReadFailed,
    }
}

pub(super) async fn run(language: Language, json: bool) -> Result<(), Failure> {
    if json || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(Failure::InvalidArguments);
    }
    let catalog = product_catalog(language).map_err(|_| Failure::InvalidArguments)?;
    let settings = public_settings().ok();
    let operator = super::configured_operator_client()
        .map_err(|error| operator_setup_error(error, settings.is_some()));
    let mut host = PickerHost {
        settings,
        operator,
        teams: HashSet::new(),
        enrolled: None,
        targets: HashMap::new(),
        reviewed: None,
        pending: None,
    };
    let mut popup = azami_plugin_herdr::picker::Popup::open(&mut host).await;
    let mut screen = Screen::open(io::stdout()).map_err(Failure::OutputFailed)?;
    let style = Style::detect(io::stdout().is_terminal(), Background::Terminal);
    let logo = Logo::new(Layout::Horizontal, Surface::Picker);
    let display = azami_plugin_herdr::picker::Display {
        label: &|key| catalog.render(key, &[]).unwrap_or_else(|_| key.to_owned()),
        language: language.tag(),
        logo_rows: logo.height(),
        logo: &|columns, rows| logo.render(columns, rows, style),
        clip,
        plain,
        wrap,
    };
    popup
        .run(&mut host, screen.output(), &display)
        .await
        .map_err(Failure::OutputFailed)
}
