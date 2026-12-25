use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crossterm::event::KeyCode;
use tokio::time::{Instant, timeout_at};

use super::{
    Activity, PickerOrigin,
    bundled::*,
    controls::{Action, Controls, Edit, Editing, Panel, Place},
    panes::{self, Binding, Pane, PaneData, RoleChoices},
    reads::{self, Directory, Pending, Updates},
    terminal::{self, PaneState, Tab},
};
use crate::HerdrWorkerHost;

fn pane_keys_blocked<T>(read: &Option<Updates<T>>, refresh: bool) -> bool {
    read.is_some() && !refresh
}

const READ_TIMEOUT: &str = "herdr-picker-read-timeout";

type Draft = super::draft::Draft<Formation>;

#[derive(Debug, PartialEq, Eq)]
enum DraftError {
    Inputs,
    Name,
    Conflict,
    Coordinator,
    Source,
}

struct TeamView<T> {
    value: Team<T>,
    choices: RoleChoices,
}

impl<T> std::ops::Deref for TeamView<T> {
    type Target = Team<T>;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl<T> TeamView<T> {
    fn selected(&self, binding: &Binding) -> Option<&str> {
        self.choices.selected(binding)
    }
    fn toggle(&mut self, pane: &Pane) -> bool {
        self.choices
            .toggle(pane, self.value.can_add, &self.value.status.vacant_role_ids)
    }
    fn can_name_role(&self, pane: &Pane) -> bool {
        self.choices.can_name_role(pane, self.can_add)
    }
    fn set_new_role(&mut self, pane: &Pane, role: &str) -> bool {
        let known = self
            .status
            .vacant_role_ids
            .iter()
            .any(|known| known == role)
            || self
                .status
                .members
                .iter()
                .flatten()
                .any(|member| member.role_id == role);
        let can_add = self.can_add;
        self.choices.set_new_role(pane, role, can_add, known)
    }
    fn cycle(&mut self, pane: &Pane, forward: bool) {
        self.choices
            .cycle(pane, forward, &self.value.status.vacant_role_ids);
    }
}

struct Addition<T> {
    rows: Vec<AdditionRow>,
    token: T,
    attempted: bool,
    failure: Option<WriteError>,
}
type Teams = Directory<TeamRow, Status>;
type TeamPage = (
    bool,
    Option<String>,
    Result<(Vec<TeamRow>, String), &'static str>,
);

struct Popup<B: Backend> {
    backend: Arc<B>,
    host: Option<Arc<HerdrWorkerHost>>,
    member_label: fn(&str) -> String,
    source_window: Option<String>,
    refresh_at: Instant,
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Intent>,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Option<Settings>,
    message: Option<&'static str>,
    pane_message: Option<&'static str>,
    pane_load: Option<Updates<Update<B::Enrolled, B::Team>>>,
    background_updates: Option<Vec<Update<B::Enrolled, B::Team>>>,
    pane_data: PaneData,
    pane_refresh_interrupted: bool,
    team_load: Option<Pending<TeamPage>>,
    origin: PickerOrigin,
    place: Place,
    seats: Vec<Seat>,
    team: Option<TeamView<B::Team>>,
    addition: Option<Addition<B::Addition>>,
    addition_result: Option<(Addition<B::Addition>, Option<String>)>,
    closure: Option<Closure<B::Closure>>,
    review_scroll: usize,
    team_index: usize,
    enrolled: Option<Arc<Source<B::Enrolled>>>,
    outcome: Option<Outcome<B::Lookup>>,
    open_shortcuts: Option<Vec<String>>,
    directory: Option<PathBuf>,
}

enum Closure<T> {
    Review(Box<ClosureReview<T>>),
    Unavailable,
    Finished(Box<ClosureResult>),
    Refused(String),
    Unknown(String),
}

impl<B: Backend> Popup<B> {
    fn start(backend: B, host: Option<HerdrWorkerHost>, member_label: fn(&str) -> String) -> Self {
        let settings = backend.settings();
        Self {
            backend: Arc::new(backend),
            host: host.map(Arc::new),
            member_label,
            source_window: None,
            refresh_at: Instant::now(),
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            panes: Vec::new(),
            teams: Teams::default(),
            settings,
            message: None,
            pane_message: None,
            pane_load: None,
            background_updates: None,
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

    fn read_panes(&mut self, refresh: bool) {
        self.pane_refresh_interrupted = false;
        self.background_updates = refresh.then(Vec::new);
        if !refresh {
            self.pane_message = Some("herdr-picker-loading");
            self.pane_data = PaneData::default();
            self.seats.clear();
            self.team = None;
            self.enrolled = None;
        }
        let origin = self.origin.clone();
        let team_index = self.team_index;
        let backend = Arc::clone(&self.backend);
        let host = self.host.clone();
        let expected = self.source_window.clone();
        self.pane_load = Some(Updates::start(|send| async move {
            let message = if let Some(host) = host {
                load(
                    &*backend,
                    &host,
                    origin,
                    expected,
                    team_index,
                    (!refresh).then_some(&send),
                    &send,
                )
                .await
            } else {
                Some("herdr-picker-create-connect")
            };
            let _ = send.send(Update::Finished(message));
        }));
    }

    // Herdr can publish the conversation before the Worker publishes the
    // corresponding selectable observation. Revisit waiting rows while open.
    fn refresh_pending(&mut self) {
        if self.pane_load.is_none()
            && self.tab == Tab::Picker
            && self.review.is_none()
            && self.addition.is_none()
            && self.closure.is_none()
            && self.edit.is_none()
            && self.outcome.is_none()
            && self.addition_result.is_none()
            && self
                .panes
                .iter()
                .any(|pane| matches!(pane.state, PaneState::Pending | PaneState::SessionChanged))
            && Instant::now() >= self.refresh_at
        {
            self.read_panes(true);
        }
    }

    fn loading(&self) -> bool {
        pane_keys_blocked(&self.pane_load, self.background_updates.is_some())
    }

    fn update_panes(&mut self, update: Update<B::Enrolled, B::Team>) {
        // Keep the last complete view available until the background read finishes.
        if let Some(updates) = &mut self.background_updates {
            if let Update::Finished(message) = update {
                let updates = self.background_updates.take().unwrap_or_default();
                if self.edit.is_none()
                    && self.review.is_none()
                    && self.addition.is_none()
                    && self.outcome.is_none()
                    && self.closure.is_none()
                    && self.addition_result.is_none()
                    && message.is_none()
                {
                    if self.message == Some("herdr-picker-first-message-help") {
                        self.message = None;
                    }
                    for update in updates {
                        self.apply_panes(update);
                    }
                }
                self.apply_panes(Update::Finished(message));
                self.refresh_displayed_panes();
            } else {
                updates.push(update);
            }
            return;
        }
        self.apply_panes(update);
        self.refresh_displayed_panes();
    }

    fn apply_panes(&mut self, update: Update<B::Enrolled, B::Team>) {
        match update {
            Update::Window(window) => self.source_window = Some(window),
            Update::Windows(windows, verified) => {
                self.pane_data.windows = windows;
                self.pane_data.verified = verified;
            }
            Update::Enrolled(enrolled) => self.enrolled = Some(enrolled),
            Update::Panes(panes) => self.pane_data.server_panes = panes,
            Update::Seats(seats) => {
                self.seats = seats;
                self.team_index = self.team_index.min(self.seats.len().saturating_sub(1));
                if self.seats.is_empty() {
                    self.team = None;
                }
            }
            Update::Team(team) => {
                let choices = self
                    .team
                    .take()
                    .filter(|old| old.status.run_id == team.status.run_id)
                    .map(|old| old.choices)
                    .unwrap_or_default();
                self.team = Some(TeamView {
                    value: *team,
                    choices,
                });
            }
            Update::Revision(revision) => {
                if let Some(team) = &mut self.team {
                    B::set_revision(&mut team.value.token, revision);
                    team.value.can_add = team.is_coordinator;
                }
            }
            Update::Finished(message) => {
                self.pane_load = None;
                self.refresh_at = Instant::now() + Duration::from_millis(350);
                self.pane_message = message.or_else(|| {
                    self.pane_data
                        .windows
                        .iter()
                        .any(|window| window.repo_unverified)
                        .then_some("herdr-picker-repo-unverified-help")
                });
            }
        }
    }

    fn refresh_displayed_panes(&mut self) {
        let node = self.enrolled.as_deref().map(|source| source.node.as_str());
        let previous = self
            .panes
            .get(self.draft.focus)
            .map(|pane| (pane.node.clone(), pane.id.clone(), pane.place));
        let fallback = self
            .team
            .as_ref()
            .and_then(|team| team.status.members.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|member| {
                let seat = member.seat.as_ref()?;
                Some(panes::UnobservedSeat {
                    node: &seat.node_id,
                    id: &seat.pane_id,
                    details: || {
                        let label = (self.member_label)(&member.member_id);
                        let activity = match member.activity {
                            terminal::MemberActivity::Available(activity) => activity,
                            _ => Activity::Unknown,
                        };
                        (label, activity)
                    },
                })
            });
        self.panes = self.pane_data.displayed(
            node,
            self.enrolled
                .as_deref()
                .map(|source| source.pane.as_str())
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
        let (Some(team), Some(addition)) = (&self.team, &mut self.addition) else {
            return;
        };
        match self
            .backend
            .confirm(
                &team.token,
                &addition.token,
                AdditionAction::Submit {
                    attempted: addition.attempted,
                },
            )
            .await
        {
            Ok(notice) => {
                if let Some(mut addition) = self.addition.take() {
                    addition.attempted = true;
                    self.addition_result = Some((addition, notice));
                }
            }
            Err(error) if error.review_again => {
                self.addition = None;
                self.message = error.title;
            }
            Err(error) => {
                addition.attempted = true;
                self.message = error.title;
                addition.failure = Some(error);
            }
        }
    }

    fn review_addition(&self) -> Option<Addition<B::Addition>> {
        let team = self.team.as_ref()?;
        let mut rows = Vec::new();
        let mut targets = HashSet::new();
        for (binding, role) in &team.choices.rows {
            let (row, pane) = self
                .panes
                .iter()
                .enumerate()
                .find(|(_, pane)| pane.binding.as_ref() == Some(binding))?;
            if !targets.insert((&binding.node, &binding.pane)) {
                return None;
            }
            rows.push(AdditionRow {
                member: String::new(),
                role: role.clone(),
                label: if pane.label.trim().is_empty() {
                    binding.pane.clone()
                } else {
                    pane.label.clone()
                },
                activity: pane.activity,
                binding: binding.clone(),
                row,
            });
        }
        let token = self
            .backend
            .addition(&team.token, &mut rows, team.choices.new_roles)?;
        Some(Addition {
            rows,
            token,
            attempted: false,
            failure: None,
        })
    }

    async fn review_closure(&mut self) {
        if let (Some(team), Some(enrolled)) = (&self.team, &self.enrolled)
            && team.is_coordinator
        {
            self.review_scroll = 0;
            self.closure = Some(
                self.backend
                    .review_closure(&team.token, &enrolled.token)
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
        self.closure = Some(match self.backend.close(&team.token, &review.token).await {
            Ok(reply) => Closure::Finished(Box::new(reply)),
            Err(CloseError::Unknown(command)) => Closure::Unknown(command),
            Err(CloseError::Refused(message)) => Closure::Refused(message),
            Err(CloseError::Changed(message)) => {
                if let Some(source) = &self.enrolled
                    && let Some(mut fresh) = self
                        .backend
                        .review_closure(&team.token, &source.token)
                        .await
                {
                    fresh.seats_changed = true;
                    Closure::Review(Box::new(fresh))
                } else {
                    Closure::Refused(message)
                }
            }
        });
    }

    fn read_teams(&mut self, more: bool) {
        let Some(source) = self.origin.pane.clone() else {
            self.message = Some("herdr-picker-source-observation");
            return;
        };
        if let Err(error) = self.backend.node_registered() {
            self.message = Some(error);
            return;
        }
        let page = if more {
            if self.teams.next.is_empty() {
                return;
            }
            self.teams.next.clone()
        } else {
            String::new()
        };
        let backend = Arc::clone(&self.backend);
        let host = self.host.clone();
        let origin = self.origin.clone();
        let previous = self.source_window.clone();
        self.team_load = Some(Box::pin(async move {
            let window = if let Some(window) = previous {
                Ok(window)
            } else if let Some(host) = host {
                let deadline = Instant::now() + Duration::from_secs(2);
                origin
                    .snapshot(&host, deadline, |_| {})
                    .await
                    .map_err(super::PickerSnapshotError::diagnostic)
                    .and_then(|snapshot| {
                        snapshot
                            .source_window()
                            .map(str::to_owned)
                            .ok_or(reads::SOURCE_OBSERVATION)
                    })
            } else {
                Err("herdr-picker-create-connect")
            };
            match window {
                Ok(window) => {
                    let page = backend.page(&source, &window, page).await;
                    let verified = page.is_ok().then_some(window);
                    (more, verified, page)
                }
                Err(error) => (more, None, Err(error)),
            }
        }));
    }

    fn finish_teams(&mut self, (more, window, result): TeamPage) {
        self.team_load = None;
        if self.source_window.is_none() {
            self.source_window = window;
        }
        match result {
            Ok((rows, next)) => self.teams.apply_page(more, rows, next, |row| &row.team_id),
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
        if let (Some(source), Some(window), Some(row)) = (
            &self.origin.pane,
            &self.source_window,
            self.teams.rows.get(self.teams.focus),
        ) {
            match self.backend.detail(source, window, &row.team_id).await {
                Ok(detail) if detail.run_id == row.team_id => self.teams.detail = Some(detail),
                Ok(_) => self.message = Some("herdr-picker-read-error"),
                Err(error) => self.message = Some(error),
            }
        }
    }

    fn review_draft(&self) -> Result<Intent, DraftError> {
        let formation = self.draft.formation.as_ref().ok_or(DraftError::Inputs)?;
        let name = &self.draft.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        if !B::valid_name(name) {
            return Err(DraftError::Name);
        }
        let mut roles = HashSet::new();
        let mut panes = HashSet::new();
        let mut seats = Vec::new();
        for (binding, index) in &self.draft.placements {
            if !roles.insert(*index) || !panes.insert((&binding.node, &binding.pane)) {
                return Err(DraftError::Conflict);
            }
            seats.push(Placement {
                role: formation.roles[*index].clone(),
                member: format!("member-{}", index + 1),
                binding: binding.clone(),
            });
        }
        if seats.iter().all(|seat| seat.role != formation.coordinator) {
            return Err(DraftError::Coordinator);
        }
        seats.sort_by_key(|seat| formation.roles.iter().position(|role| *role == seat.role));
        Ok(Intent {
            formation: formation.clone(),
            formation_toml: self.draft.source.clone(),
            name: name.clone(),
            seats,
            communication: String::new(),
        })
    }

    fn review_intent(&self) -> Result<Intent, DraftError> {
        if self.draft.formation.is_some() {
            return self.review_draft();
        }
        let name = &self.draft.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        let formation_toml = B::standard_formation(name).ok_or(DraftError::Name)?;
        let binding = self
            .panes
            .iter()
            .find(|pane| pane.source)
            .and_then(|pane| pane.binding.clone())
            .ok_or(DraftError::Source)?;
        let formation = B::parse(&formation_toml).map_err(|_| DraftError::Name)?;
        let seat = Placement {
            role: formation.coordinator.clone(),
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
                        seat.role == intent.formation.coordinator
                            && enrolled.is_source(&seat.binding)
                    })
                {
                    self.message = Some("herdr-picker-coordinator-local");
                    return;
                }
                intent.communication = self.backend.communication(self.directory.as_deref());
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
        match self.backend.create(&enrolled.token, intent).await {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(error) => self.message = Some(error),
        }
    }

    fn explain_addition(&mut self) {
        self.message = self
            .panes
            .get(self.draft.focus)
            .and_then(|pane| pane.state.selection_help())
            .or(self.pane_message)
            .or(Some(
                if self.team.as_ref().is_some_and(|team| team.can_add) {
                    "herdr-picker-add-select"
                } else {
                    "herdr-picker-add-unavailable"
                },
            ));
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
                    self.pane_refresh_interrupted = self.background_updates.take().is_none();
                }
                self.tab = tab;
                if tab == Tab::Picker && self.pane_refresh_interrupted {
                    self.read_panes(false);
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
                    if self.draft.load_from(B::parse).is_err() {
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
                            self.explain_addition();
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
                        Outcome::Created { lookup, .. } | Outcome::Unknown { lookup, .. } => lookup,
                    };
                    let found = self.backend.lookup(&enrolled.token, lookup).await;
                    self.outcome = Some(match (found, outcome) {
                        (
                            Some(result),
                            Outcome::Created { lookup, .. } | Outcome::Unknown { lookup, .. },
                        ) => Outcome::Created { result, lookup },
                        (None, known) => known,
                    });
                }
            }
            Action::RefreshAddition => {
                if let (Some(team), Some((addition, status))) =
                    (&self.team, &mut self.addition_result)
                    && let Ok(notice) = self
                        .backend
                        .confirm(&team.token, &addition.token, AdditionAction::RefreshNotice)
                        .await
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
            Action::RefreshPanes => self.read_panes(false),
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
                self.read_panes(false);
            }
            Action::SelectRole => {
                if let (Some(team), Some(pane)) = (&mut self.team, self.panes.get(self.draft.focus))
                    && team.toggle(pane)
                {
                    self.edit = Some(Editing {
                        field: Edit::NewRole,
                        value: String::new(),
                    });
                } else if !self
                    .team
                    .as_ref()
                    .zip(self.panes.get(self.draft.focus))
                    .is_some_and(|(team, pane)| team.can_add && pane.binding.is_some())
                {
                    self.explain_addition();
                }
            }
            Action::CycleRole(forward) => {
                if self.seats.is_empty() {
                    let count = self
                        .draft
                        .formation
                        .as_ref()
                        .map_or(0, |formation| formation.roles.len());
                    self.draft.cycle_by(&self.panes, forward, count);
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
                self.addition = self.review_addition();
                if self.addition.is_none() {
                    self.explain_addition();
                }
            }
            Action::MoveTeam(forward) => self.teams.move_focus(forward),
            Action::ReadTeam => self.read_team().await,
            Action::ReadTeams(more) => self.read_teams(more),
        }
        true
    }
}

async fn load<B: Backend>(
    backend: &B,
    host: &HerdrWorkerHost,
    origin: PickerOrigin,
    expected: Option<String>,
    team_index: usize,
    preview: Option<&tokio::sync::mpsc::UnboundedSender<Update<B::Enrolled, B::Team>>>,
    send: &tokio::sync::mpsc::UnboundedSender<Update<B::Enrolled, B::Team>>,
) -> Option<&'static str> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let Some(source) = origin.pane.clone() else {
        return Some("herdr-picker-create-window");
    };
    let snapshot = match origin
        .snapshot(host, deadline, |windows| {
            if let Some(preview) = preview {
                let _ = preview.send(Update::Windows(windows, false));
            }
        })
        .await
    {
        Ok(snapshot) => snapshot,
        Err(error) => return Some(error.diagnostic()),
    };
    let Some(window) = snapshot
        .source_window()
        .map(str::to_owned)
        .filter(|window| expected.as_ref().is_none_or(|original| original == window))
    else {
        return Some(reads::SOURCE_OBSERVATION);
    };
    let _ = send.send(Update::Window(window.clone()));
    let (publish, resolved) = tokio::sync::oneshot::channel::<Vec<Target>>();
    let (_, message) = tokio::join!(
        async {
            let mut windows = snapshot.windows(deadline).await;
            if let Ok(targets) = resolved.await {
                for row in &mut windows {
                    if let Some(target) = targets.iter().find(|target| {
                        target.source == row.id
                            && row.window_id.is_some()
                            && row.window_id == target.window
                    }) {
                        row.adopted = Some((target.adopted.clone(), target.session.clone()));
                    }
                }
                let _ = send.send(Update::Windows(windows, true));
            }
        },
        async {
            let targets = match timeout_at(deadline, backend.resolve()).await {
                Ok(Ok(targets)) => targets,
                Ok(Err(message)) => return Some(message),
                Err(_) => return Some(READ_TIMEOUT),
            };
            let _ = publish.send(targets);
            backend
                .read(source, window, team_index, deadline, send)
                .await
        },
    );
    message
}

pub async fn run<B: Backend>(
    output: &mut impl io::Write,
    backend: B,
    host: Option<HerdrWorkerHost>,
    copy: &Copy<'_>,
) -> io::Result<()> {
    let mut popup = Popup::start(backend, host, copy.member_label);
    popup.open_shortcuts = super::open_shortcuts();
    popup.origin = PickerOrigin::capture();
    popup.directory = popup.origin.directory().map(Path::to_path_buf);
    if let Some(directory) = &popup.directory {
        popup.draft.path = directory
            .join("formation.toml")
            .to_string_lossy()
            .into_owned();
        if let Err(error) = popup.draft.load_from(B::parse) {
            popup.draft.path.clear();
            if error.kind() != io::ErrorKind::NotFound {
                popup.message = Some("herdr-picker-file-error");
            }
        }
    }
    popup.read_panes(false);
    terminal::run(
        output,
        &mut Session {
            popup: &mut popup,
            copy,
        },
    )
    .await
}

mod screen;
use screen::Session;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pending_window_read_does_not_swallow_role_keys() {
        let (_release, held) = tokio::sync::oneshot::channel::<()>();
        let mut read = Some(Updates::start(|updates| async move {
            updates.send(PaneState::Pending).unwrap();
            let _ = held.await;
        }));
        assert!(read.as_mut().unwrap().next().await == PaneState::Pending);
        let controls = || Controls {
            tab: Tab::Picker,
            panel: Panel::Windows,
            loading: pane_keys_blocked(&read, true),
            seated: true,
            multiple_seats: false,
            dismissible: false,
        };
        assert!(matches!(
            controls().action(KeyCode::Char('n'), &mut None),
            Action::Edit(Edit::NewRole)
        ));
        assert!(matches!(
            controls().action(KeyCode::Char(' '), &mut None),
            Action::SelectRole
        ));
        assert!(matches!(
            controls().action(KeyCode::Enter, &mut None),
            Action::ReviewAddition
        ));
    }
}
