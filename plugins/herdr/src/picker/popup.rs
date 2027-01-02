use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use crossterm::event::KeyCode;
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Instant, timeout_at},
};

use super::{
    Activity, PickerOrigin,
    bundled::*,
    controls::{Action, Button, Controls, Edit, Editing, Panel, Place},
    panes::{self, Binding, Pane, PaneData},
    reads::{self, Directory, PaneReadFailure, Pending, Updates},
    terminal::{self, PaneState, SeatMark, Tab},
};
use crate::{HerdrWorkerHost, observation::subscribe_lifecycle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    Loading,
    ReviewReading,
    ReadFailure(PaneReadFailure),
    Label(&'static str),
}

impl Notice {
    fn label(self) -> &'static str {
        match self {
            Self::Loading => "herdr-picker-loading",
            Self::ReviewReading => "herdr-picker-review-reading",
            Self::ReadFailure(error) => error.label(),
            Self::Label(key) => key,
        }
    }
}

fn pane_keys_blocked<T>(read: &Option<Updates<T>>, refresh: bool) -> bool {
    read.is_some() && !refresh
}

type Draft = super::draft::Draft<Formation>;

#[derive(Debug, PartialEq, Eq)]
enum DraftError {
    Inputs,
    Name,
    Conflict,
    Source,
}

struct TeamView<T> {
    value: Team<T>,
    draft: SeatDraft,
}

impl<T> std::ops::Deref for TeamView<T> {
    type Target = Team<T>;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

#[derive(Default)]
struct SeatDraft {
    additions: Vec<Binding>,
    removals: Vec<SeatedMember>,
    exchange: Option<[SeatedMember; 2]>,
    changed: Vec<(String, String)>,
    recheck_rejection: bool,
}

impl<T> TeamView<T> {
    fn member_at(&self, pane: &Pane) -> Option<&Member> {
        self.status.members.as_ref()?.iter().find(|member| {
            if let Some(id) = &pane.unobserved_member {
                return member.member_id == *id;
            }
            member.seat.as_ref().is_some_and(|seat| {
                pane.matches_window(
                    &seat.node_id,
                    &seat.pane_id,
                    seat.window_id(),
                    seat.session(),
                )
            })
        })
    }

    fn mark(&self, pane: &Pane) -> Option<SeatMark> {
        let observed = pane.unobserved_member.is_none();
        if observed
            && self
                .draft
                .additions
                .iter()
                .any(|binding| binding.is_shown_by(pane))
        {
            Some(SeatMark::Member)
        } else if observed
            && self.draft.exchange.as_ref().is_some_and(|[_, target]| {
                pane.matches_window(
                    &target.node,
                    &target.pane,
                    target.evidence.window.as_deref(),
                    &target.evidence.session,
                )
            })
        {
            Some(SeatMark::Coordinator)
        } else if let Some(member) = self.member_at(pane) {
            if observed && member.is_coordinator && self.draft.exchange.is_some() {
                Some(SeatMark::Member)
            } else if self
                .draft
                .removals
                .iter()
                .any(|row| row.member == member.member_id)
            {
                Some(SeatMark::Remove)
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| self.changed(pane).then_some(SeatMark::Changed))
    }

    fn changed(&self, pane: &Pane) -> bool {
        self.draft
            .changed
            .iter()
            .any(|(node, id)| *node == pane.node && *id == pane.id)
    }

    fn toggle(&mut self, pane: &Pane, source: Option<&Pane>) -> Option<&'static str> {
        if !self.can_add {
            return Some("herdr-picker-add-unavailable");
        }
        self.draft
            .changed
            .retain(|(node, id)| *node != pane.node || *id != pane.id);
        let Some(member) = self.member_at(pane) else {
            if let Some(index) = self
                .draft
                .additions
                .iter()
                .position(|binding| binding.is_shown_by(pane))
            {
                self.draft.additions.remove(index);
            } else if let Some(binding) = pane.vacancy() {
                self.draft.additions.push(binding.clone());
            } else {
                return pane.state.selection_help();
            }
            return None;
        };
        if !member.open_tasks.is_empty() {
            let member_id = member.member_id.clone();
            self.draft.removals.retain(|row| row.member != member_id);
            if self
                .draft
                .exchange
                .as_ref()
                .is_some_and(|pair| pair.iter().any(|row| row.member == member_id))
            {
                self.draft.exchange = None;
            }
            return Some("herdr-picker-seat-open-tasks");
        }
        if member.is_coordinator {
            return if self.draft.exchange.take().is_some() {
                None
            } else {
                Some("herdr-picker-choose-coordinator")
            };
        }
        if let Some(index) = self
            .draft
            .removals
            .iter()
            .position(|row| row.member == member.member_id)
        {
            self.draft.removals.remove(index);
            if self
                .status
                .members
                .iter()
                .flatten()
                .any(|member| member.is_coordinator && !member.open_tasks.is_empty())
            {
                return Some("herdr-picker-seat-open-tasks");
            }
            let pair = |pane: &Pane| {
                pane.binding.as_ref()?;
                seated_member(self.member_at(pane)?, pane)
            };
            self.draft.exchange = source.and_then(|source| Some([pair(source)?, pair(pane)?]));
            if self.draft.exchange.is_none() {
                return pane
                    .state
                    .selection_help()
                    .or(Some("herdr-picker-exchange-unavailable"));
            }
        } else if self
            .draft
            .exchange
            .as_ref()
            .is_some_and(|[_, row]| row.member == member.member_id)
        {
            self.draft.exchange = None;
        } else if let Some(row) = seated_member(member, pane) {
            self.draft.removals.push(row);
        } else {
            return Some("herdr-picker-seat-changed-help");
        }
        None
    }

    fn reconcile(&mut self, panes: &[Pane]) -> bool {
        let mut draft = std::mem::take(&mut self.draft);
        let mut changed = Vec::new();
        // A session mismatch badge also covers a missing adoption. Use the
        // verified binding or the seat record to tell that a mark changed.
        let pane_changed = |pane: &Pane, binding: Option<&Binding>| {
            binding
                .zip(pane.binding.as_ref())
                .is_some_and(|(reviewed, current)| reviewed.disagrees_with(current))
        };
        let seat_changed = |row: &SeatedMember| {
            let ledger_changed = self.status.members.as_ref().is_some_and(|members| {
                !members.iter().any(|member| {
                    member.member_id == row.member
                        && member.role_id == row.role
                        && member.seat.as_ref().is_some_and(|seat| {
                            seat.node_id == row.node
                                && seat.pane_id == row.pane
                                && seat
                                    .evidence
                                    .as_ref()
                                    .is_none_or(|current| !row.evidence.disagrees_with(current))
                        })
                })
            });
            ledger_changed
                || panes
                    .iter()
                    .filter(|pane| {
                        pane.unobserved_member.is_none()
                            && pane.node == row.node
                            && pane.id == row.pane
                    })
                    .any(|pane| {
                        pane_changed(pane, row.binding.as_ref())
                            || (row.observed
                                && pane.window_match(
                                    &row.node,
                                    &row.pane,
                                    row.evidence.window.as_deref(),
                                    &row.evidence.session,
                                ) == panes::WindowMatch::Different)
                    })
        };
        draft.additions.retain_mut(|binding| {
            let pane = panes.iter().find(|pane| binding.is_shown_by(pane));
            if let Some(pane) = pane.filter(|pane| self.member_at(pane).is_none()) {
                if let Some(current) = pane
                    .vacancy()
                    .filter(|current| binding.continues_as(current))
                {
                    // Submit the evidence that the Server holds now.
                    binding.clone_from(current);
                    return true;
                }
                if !pane_changed(pane, Some(binding)) {
                    return true;
                }
            }
            // The badge belongs to the row on screen, whose address may be newer.
            changed.push(pane.map_or_else(
                || (binding.node.clone(), binding.pane.clone()),
                |pane| (pane.node.clone(), pane.id.clone()),
            ));
            false
        });
        draft.removals.retain(|row| {
            let differs = seat_changed(row);
            if differs {
                changed.push((row.node.clone(), row.pane.clone()));
            }
            !differs
        });
        if let Some(pair) = &draft.exchange {
            let before = changed.len();
            for row in pair.iter().filter(|row| seat_changed(row)) {
                changed.push((row.node.clone(), row.pane.clone()));
            }
            if before != changed.len() {
                draft.exchange = None;
            }
        }
        let changed_any = !changed.is_empty();
        draft.changed.extend(changed);
        self.draft = draft;
        changed_any
    }
}

impl SeatEvidence {
    fn disagrees_with(&self, current: &Self) -> bool {
        self.session != current.session
            || [
                self.window.as_ref().zip(current.window.as_ref()),
                self.revision.as_ref().zip(current.revision.as_ref()),
            ]
            .into_iter()
            .flatten()
            .any(|(reviewed, current)| reviewed != current)
    }
}

fn seated_member(member: &Member, pane: &Pane) -> Option<SeatedMember> {
    let seat = member.seat.as_ref()?;
    Some(SeatedMember {
        member: member.member_id.clone(),
        role: member.role_id.clone(),
        node: seat.node_id.clone(),
        pane: seat.pane_id.clone(),
        evidence: seat.evidence.clone()?,
        binding: pane.binding.clone(),
        observed: pane.unobserved_member.is_none(),
    })
}

struct Addition<T> {
    rows: Vec<AdditionRow>,
    token: Option<T>,
    changes: SeatChanges,
    combined: bool,
    additions_applied: bool,
    notice: Option<String>,
    attempted: bool,
    command: String,
    changes_unknown: bool,
    observed_roles: Option<Vec<(String, String)>>,
    refused: bool,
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
    shell_origin: bool,
    last_pane_read: Instant,
    pane_changes: Option<watch::Receiver<()>>,
    tab: Tab,
    draft: Draft,
    edit: Option<Editing>,
    review: Option<Intent>,
    panes: Vec<Pane>,
    teams: Teams,
    settings: Option<SettingsDetails>,
    settings_load: Option<Pending<SettingsDetails>>,
    message: Option<Notice>,
    pane_message: Option<Notice>,
    pane_load: Option<Updates<Update<B::Enrolled, B::Team>>>,
    background_updates: Option<Vec<Update<B::Enrolled, B::Team>>>,
    pane_data: PaneData,
    pane_refresh_interrupted: bool,
    team_load: Option<Pending<TeamPage>>,
    origin: PickerOrigin,
    place: Place,
    button: Option<Button>,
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
    Unknown(Box<ClosureReview<T>>),
}

impl<B: Backend> Popup<B> {
    fn start(backend: B, host: Option<HerdrWorkerHost>, member_label: fn(&str) -> String) -> Self {
        Self {
            backend: Arc::new(backend),
            host: host.map(Arc::new),
            member_label,
            source_window: None,
            shell_origin: false,
            last_pane_read: Instant::now(),
            pane_changes: None,
            tab: Tab::Picker,
            draft: Draft::default(),
            edit: None,
            review: None,
            panes: Vec::new(),
            teams: Teams::default(),
            settings: None,
            settings_load: None,
            message: None,
            pane_message: None,
            pane_load: None,
            background_updates: None,
            pane_data: PaneData::default(),
            pane_refresh_interrupted: false,
            team_load: None,
            origin: PickerOrigin::default(),
            place: Place::Nearby,
            button: None,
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

    fn visible(&self, pane: &Pane) -> bool {
        pane.place == self.place
            || self
                .team
                .as_ref()
                .is_some_and(|team| team.member_at(pane).is_some())
    }

    fn read_panes(&mut self, refresh: bool) {
        if let Some(changes) = &mut self.pane_changes {
            changes.mark_unchanged();
        }
        self.pane_refresh_interrupted = false;
        self.background_updates = refresh.then(Vec::new);
        if !refresh {
            self.pane_message = Some(Notice::Loading);
            self.pane_data = PaneData::default();
            if let Some(team) = &mut self.team {
                team.value.can_add = false;
            }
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
                Some(PaneReadFailure::Message("herdr-picker-create-connect"))
            };
            let _ = send.send(Update::Finished(message));
        }));
    }

    fn refresh_unresolved(&mut self) {
        if self.pane_load.is_some()
            || self.tab == Tab::Settings
            || self.review.is_some()
            || self.addition.is_some()
            || self.closure.is_some()
            || self.edit.is_some()
            || self.outcome.is_some()
            || self.addition_result.is_some()
        {
            return;
        }
        let mut unresolved = self
            .panes
            .iter()
            .filter(|pane| pane.state != PaneState::Ready)
            .peekable();
        if unresolved.peek().is_none() {
            return;
        }
        let host_changed = self
            .pane_changes
            .as_ref()
            .is_some_and(|changes| matches!(changes.has_changed(), Ok(true)));
        // A Herdr event can precede the Worker's adoption. Keep checking for the
        // later observation, at a lower rate when all we know is that a row is unresolved.
        let delay = if host_changed || unresolved.any(|pane| pane.agent.is_some()) {
            Duration::from_millis(350)
        } else {
            Duration::from_millis(1500)
        };
        if self.last_pane_read.elapsed() >= delay {
            self.read_panes(true);
        }
    }

    fn loading(&self) -> bool {
        pane_keys_blocked(
            &self.pane_load,
            self.background_updates.is_some() && self.pane_message != Some(Notice::Loading),
        )
    }

    fn refresh_panes(&mut self) {
        self.read_panes(true);
        self.pane_message = Some(Notice::Loading);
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
                    for update in updates {
                        self.apply_panes(update);
                    }
                }
                self.apply_panes(Update::Finished(message));
                self.refresh_displayed_panes(message.is_none());
            } else {
                updates.push(update);
            }
            return;
        }
        let completed = matches!(update, Update::Finished(None));
        self.apply_panes(update);
        self.refresh_displayed_panes(completed);
    }

    fn apply_panes(&mut self, update: Update<B::Enrolled, B::Team>) {
        let reads_as_node = self.reads_as_node();
        match update {
            Update::Window { id, has_agent } => {
                self.source_window = Some(id);
                self.shell_origin = !has_agent;
            }
            Update::Windows(windows, verified) => {
                self.pane_data.windows = windows;
                self.pane_data.verified = verified;
            }
            Update::Enrolled(enrolled) => self.enrolled = enrolled,
            Update::Panes(node, panes) => {
                self.pane_data.node = Some(node);
                self.pane_data.server_panes = panes;
            }
            Update::Seats(seats) => {
                self.seats = seats;
                self.team_index = self.team_index.min(self.seats.len().saturating_sub(1));
                if self.seats.is_empty() {
                    self.team = None;
                }
            }
            Update::Team(team) => {
                let draft = self
                    .team
                    .take()
                    .filter(|old| old.status.run_id == team.status.run_id)
                    .map(|old| old.draft)
                    .unwrap_or_default();
                self.team = Some(TeamView {
                    value: *team,
                    draft,
                });
            }
            Update::Finished(message) => {
                self.pane_load = None;
                if self.message == Some(Notice::ReviewReading) {
                    self.message = None;
                }
                self.last_pane_read = Instant::now();
                self.pane_message = message.map(Notice::ReadFailure).or_else(|| {
                    self.pane_data
                        .windows
                        .iter()
                        .any(|window| window.repo_unverified)
                        .then_some(Notice::Label("herdr-picker-repo-unverified-help"))
                });
                if self.tab == Tab::Teams && !self.teams.loaded && self.team_load.is_none() {
                    self.read_teams(false);
                }
            }
        }
        if reads_as_node != self.reads_as_node() {
            self.teams.discard(&mut self.team_load);
        }
    }

    fn refresh_displayed_panes(&mut self, completed: bool) {
        let node = self.pane_data.node.as_deref();
        let previous = std::mem::take(&mut self.panes);
        let focused = previous.get(self.draft.focus);
        // Keep preview rows in place while their seat bindings are still being read.
        let fallback = self
            .team
            .as_ref()
            .filter(|_| self.pane_data.verified || !self.loading())
            .and_then(|team| team.status.members.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|member| {
                let seat = member.seat.as_ref()?;
                Some(panes::UnobservedSeat {
                    member: &member.member_id,
                    node: &seat.node_id,
                    id: &seat.pane_id,
                    window_id: seat.window_id(),
                    session: seat.session(),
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
                self.message = Some(Notice::Label("herdr-picker-changed"));
            }
        }
        if completed && let Some(team) = self.team.as_mut().filter(|team| team.can_add) {
            let changed = team.reconcile(&self.panes);
            if std::mem::take(&mut team.draft.recheck_rejection) {
                self.message = Some(Notice::Label(if changed {
                    "herdr-picker-seat-changed-help"
                } else {
                    "herdr-picker-adjust-row-unknown"
                }));
            }
        }
        self.panes.sort_by_key(|pane| pane.place != self.place);
        self.draft.focus = panes::restore_focus(&self.panes, |pane| self.visible(pane), focused);
    }

    async fn confirm_addition(&mut self) {
        let (Some(team), Some(addition)) = (&self.team, &mut self.addition) else {
            return;
        };
        if addition.refused {
            return;
        }
        if let Some(token) = &addition.token
            && !addition.additions_applied
            && !addition.combined
        {
            match self
                .backend
                .confirm(
                    &team.token,
                    token,
                    AdditionAction::Submit {
                        attempted: addition.attempted,
                    },
                )
                .await
            {
                Ok(status) => {
                    addition.attempted = true;
                    addition.additions_applied = true;
                    addition.notice = status;
                    addition.failure = None;
                }
                Err(error) => {
                    addition.attempted = true;
                    addition.refused = error.review_again;
                    self.message = error.title.map(Notice::Label);
                    addition.failure = Some(error);
                    return;
                }
            }
        }
        if !addition.changes.is_empty() {
            let exchange = addition.changes.exchange.is_some();
            if !addition.changes_unknown || !exchange {
                let additions = addition.token.as_ref().filter(|_| addition.combined);
                match self
                    .backend
                    .adjust(
                        &team.token,
                        &addition.changes,
                        additions,
                        &addition.command,
                        addition.changes_unknown,
                    )
                    .await
                {
                    Ok(AdjustmentOutcome::Applied) => addition.changes_unknown = false,
                    Err(error) if !addition.changes_unknown => {
                        self.message = error.title.map(Notice::Label);
                        addition.failure = Some(error);
                        addition.refused = true;
                        return;
                    }
                    Ok(AdjustmentOutcome::Unknown) | Err(_) => addition.changes_unknown = true,
                }
            }
            if addition.changes_unknown {
                if exchange && let Some(source) = self.enrolled.as_deref() {
                    addition.observed_roles =
                        self.backend.seat_roles(&team.token, &source.token).await;
                }
                self.message = Some(Notice::Label("herdr-picker-adjust-verify"));
                return;
            }
        }
        if let Some(mut addition) = self.addition.take() {
            self.message = None;
            let notice = addition.notice.take();
            self.addition_result = Some((addition, notice));
        }
    }

    fn review_addition(&self) -> Option<Addition<B::Addition>> {
        let team = self.team.as_ref().filter(|team| team.can_add)?;
        let mut rows = Vec::new();
        let members = team.status.members.as_ref()?;
        let removals = team.draft.removals.clone();
        let exchange = team.draft.exchange.clone();
        let changes = SeatChanges { removals, exchange };
        let vacant = team
            .status
            .vacant_role_ids
            .iter()
            .cloned()
            .chain(changes.removals.iter().map(|member| member.role.clone()))
            .collect::<Vec<_>>();
        let new_roles = team.draft.additions.len() > vacant.len();
        let roles = if new_roles {
            (2..)
                .map(|index| format!("member-{index}"))
                .filter(|role| {
                    !team.status.vacant_role_ids.contains(role)
                        && !members.iter().any(|member| member.role_id == *role)
                })
                .take(team.draft.additions.len())
                .collect::<Vec<_>>()
        } else {
            vacant
        };
        for (binding, role) in team.draft.additions.iter().zip(roles) {
            rows.push(AdditionRow {
                role,
                binding: binding.clone(),
            });
        }
        let token = if rows.is_empty() {
            if changes.is_empty() {
                return None;
            }
            None
        } else {
            Some(self.backend.addition(&team.token, &mut rows, new_roles)?)
        };
        let combined = token.is_some() && !new_roles && !changes.is_empty();
        let command = if changes.is_empty() {
            String::new()
        } else {
            self.backend.adjustment_id()
        };
        Some(Addition {
            rows,
            token,
            changes,
            combined,
            additions_applied: false,
            notice: None,
            attempted: false,
            command,
            changes_unknown: false,
            observed_roles: None,
            refused: false,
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
        } else {
            self.message = Some(Notice::Label("herdr-picker-disband-unavailable"));
        }
    }

    async fn confirm_closure(&mut self) {
        let Some(team) = &self.team else {
            return;
        };
        let (review, lookup) = match self.closure.take() {
            Some(Closure::Review(review)) if review.can_close() => (review, false),
            Some(Closure::Unknown(review)) => (review, true),
            other => {
                self.closure = other;
                return;
            }
        };
        self.review_scroll = 0;
        self.closure = Some(
            match self.backend.close(&team.token, &review.token, lookup).await {
                Ok(reply) => Closure::Finished(Box::new(reply)),
                Err(CloseError::Unknown) => Closure::Unknown(review),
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
            },
        );
    }

    fn reads_as_node(&self) -> bool {
        self.shell_origin || (self.pane_data.node.is_some() && self.enrolled.is_none())
    }

    fn read_teams(&mut self, more: bool) {
        if !self.teams.loaded {
            if self.pane_refresh_interrupted {
                self.read_panes(false);
            }
            if self.pane_load.is_some() {
                return;
            }
        }
        let Some(source) = self.origin.pane.clone() else {
            self.message = Some(Notice::Label("herdr-picker-source-observation"));
            return;
        };
        if let Err(error) = self.backend.node_registered() {
            self.message = Some(Notice::Label(error));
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
        let reads_as_node = self.reads_as_node();
        self.team_load = Some(Box::pin(async move {
            if reads_as_node {
                return (more, None, backend.node_page(page).await);
            }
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
            Ok((rows, next)) => {
                apply_team_page(
                    &mut self.teams,
                    more,
                    rows,
                    next,
                    &self.seats,
                    self.team_index,
                );
            }
            Err(error) => {
                if !more {
                    self.teams = Teams::default();
                }
                if self.tab == Tab::Teams {
                    self.message = Some(Notice::Label(error));
                }
            }
        }
    }

    async fn read_team(&mut self) {
        self.teams.detail = None;
        if self.reads_as_node() {
            self.message = Some(Notice::Label("herdr-picker-team-status-denied"));
            return;
        }
        if let (Some(source), Some(window), Some(row)) = (
            &self.origin.pane,
            &self.source_window,
            self.teams.rows.get(self.teams.focus),
        ) {
            match self.backend.detail(source, window, &row.team_id).await {
                Ok(detail) if detail.run_id == row.team_id => self.teams.detail = Some(detail),
                Ok(_) => self.message = Some(Notice::Label("herdr-picker-read-error")),
                Err(error) => self.message = Some(Notice::Label(error)),
            }
        }
    }

    fn coordinator(&self) -> Option<&Binding> {
        if let Some(selected) = &self.draft.coordinator {
            return self
                .panes
                .iter()
                .filter_map(Pane::vacancy)
                .find(|binding| *binding == selected);
        }
        self.panes
            .iter()
            .find(|pane| pane.source)
            .and_then(Pane::vacancy)
            .filter(|binding| !binding.session.is_empty())
    }

    fn select_coordinator(&mut self) {
        if self.loading() {
            self.message = Some(Notice::Label("herdr-picker-role-reading"));
        } else if let Some(pane) = self.panes.get(self.draft.focus) {
            if let Some(binding) = pane
                .vacancy()
                .filter(|binding| binding.local.is_some() && !binding.session.is_empty())
            {
                self.draft.select_coordinator(binding);
            } else {
                self.message = pane
                    .state
                    .selection_help()
                    .or(Some("herdr-picker-create-choose-coordinator"))
                    .map(Notice::Label);
            }
        }
    }

    fn review_intent(&self) -> Result<Intent, DraftError> {
        let name = &self.draft.name;
        if name.is_empty() {
            return Err(DraftError::Inputs);
        }
        if !B::valid_name(name) {
            return Err(DraftError::Name);
        }
        let formation_toml = if self.draft.formation.is_some() {
            self.draft.source.clone()
        } else {
            use std::fmt::Write as _;
            let mut source = B::standard_formation(name).ok_or(DraftError::Name)?;
            for index in 2..=self.draft.placements.len() + 1 {
                writeln!(source, "[[roles]]\nid = 'member-{index}'").expect("writing to a String");
            }
            source
        };
        let formation = B::parse(&formation_toml).map_err(|_| DraftError::Name)?;
        let source = self.coordinator().cloned().ok_or(DraftError::Source)?;
        let roles = formation
            .roles
            .iter()
            .filter(|role| *role != &formation.coordinator);
        let mut assignments = std::collections::HashMap::new();
        for (index, (binding, choice)) in self.draft.placements.iter().enumerate() {
            let selected = if self.draft.formation.is_some() {
                *choice
            } else {
                index
            };
            let role = roles.clone().nth(selected).ok_or(DraftError::Conflict)?;
            if assignments.insert(role, binding).is_some() {
                return Err(DraftError::Conflict);
            }
        }
        let seats = formation
            .roles
            .iter()
            .enumerate()
            .filter_map(|(index, role)| {
                let binding = if role == &formation.coordinator {
                    &source
                } else {
                    assignments.get(role)?
                };
                Some(Placement {
                    role: role.clone(),
                    member: format!("member-{}", index + 1),
                    binding: binding.clone(),
                })
            })
            .collect();
        Ok(Intent {
            formation,
            formation_toml,
            name: name.clone(),
            seats,
            communication: String::new(),
        })
    }

    fn begin_review(&mut self) {
        match self.review_intent() {
            Ok(mut intent) => {
                intent.communication = self.backend.communication(self.directory.as_deref());
                self.review = Some(intent);
            }
            Err(error) => {
                self.message = Some(Notice::Label(match error {
                    DraftError::Inputs => "herdr-picker-required",
                    DraftError::Name => "herdr-picker-name-invalid",
                    DraftError::Conflict => "herdr-picker-conflict",
                    DraftError::Source => "herdr-picker-create-choose-coordinator",
                }));
            }
        }
    }

    async fn confirm_create(&mut self) {
        let Some(intent) = &self.review else {
            return;
        };
        match self.backend.create(intent).await {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(CreateError::NotSent(error)) => {
                self.message = Some(Notice::Label(error));
                return;
            }
            Err(CreateError::ReviewAgain(error)) => self.message = Some(Notice::Label(error)),
        }
        self.review = None;
    }

    fn explain_addition(&mut self) {
        self.message = self
            .panes
            .get(self.draft.focus)
            .and_then(|pane| pane.state.selection_help())
            .map(Notice::Label)
            .or(self.pane_message)
            .or(Some(Notice::Label(
                if self.team.as_ref().is_some_and(|team| team.can_add) {
                    "herdr-picker-add-select"
                } else {
                    "herdr-picker-add-unavailable"
                },
            )));
    }

    async fn key(&mut self, key: KeyCode) -> bool {
        self.message = None;
        let panel = if matches!(self.closure, Some(Closure::Unknown(_))) {
            Panel::CloseLookup
        } else if let Some(closure) = &self.closure {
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
                || self.addition.as_ref().is_some_and(|addition| {
                    !addition.attempted && !addition.changes_unknown && !addition.refused
                })
                || self.review.is_some(),
            button: self.button,
        };
        match controls.action(key, &mut self.edit) {
            Action::None => {}
            Action::ShowLoadingHint => self.message = Some(Notice::ReviewReading),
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
            Action::FocusActions => {
                self.button = if self.button.is_some() {
                    None
                } else {
                    Some(Button::Confirm)
                };
            }
            Action::MoveAction(back) => self.button = self.button.map(|button| button.step(back)),
            Action::Switch(tab) => {
                self.button = None;
                self.closure = None;
                if tab != Tab::Teams && self.pane_load.take().is_some() {
                    self.pane_refresh_interrupted = self.background_updates.take().is_none();
                }
                self.tab = tab;
                if tab == Tab::Picker && self.pane_refresh_interrupted {
                    self.read_panes(false);
                }
                if tab == Tab::Teams && !self.teams.loaded && self.team_load.is_none() {
                    self.read_teams(false);
                }
                if tab == Tab::Settings && self.settings_load.is_none() {
                    self.settings = None;
                    let backend = Arc::clone(&self.backend);
                    self.settings_load =
                        Some(Box::pin(async move { backend.settings_details().await }));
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
                        self.message = Some(Notice::Label("herdr-picker-file-error"));
                    }
                }
                Edit::Name => self.draft.name = edit.value,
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
                };
                self.edit = Some(Editing { field, value });
            }
            Action::CloseReview => self.review_closure().await,
            Action::ConfirmClose => self.confirm_closure().await,
            Action::LookupCreate => {
                if let Some(outcome) = self.outcome.take() {
                    let lookup = match &outcome {
                        Outcome::Created { lookup, .. } | Outcome::Unknown { lookup, .. } => lookup,
                    };
                    let found = self.backend.lookup(lookup).await;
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
                    && status.is_some()
                    && let Some(token) = &addition.token
                    && let Ok(notice) = self
                        .backend
                        .confirm(&team.token, token, AdditionAction::RefreshNotice)
                        .await
                {
                    *status = notice;
                }
            }
            Action::ConfirmAddition => self.confirm_addition().await,
            Action::ResetSeats => {
                if self
                    .addition
                    .as_ref()
                    .is_some_and(|addition| addition.refused)
                    && let Some(addition) = self.addition.take()
                {
                    if let Some(team) = &mut self.team {
                        if addition.additions_applied {
                            team.draft.additions.clear();
                        }
                        team.draft.recheck_rejection = true;
                    }
                    self.button = None;
                    self.refresh_panes();
                }
            }
            Action::ConfirmCreate => self.confirm_create().await,
            Action::Scroll(forward) => {
                self.review_scroll = if forward {
                    self.review_scroll.saturating_add(1)
                } else {
                    self.review_scroll.saturating_sub(1)
                };
            }
            Action::RefreshPanes => {
                self.review = None;
                self.refresh_panes();
            }
            Action::SwitchPlace => {
                self.place = self.place.next();
                self.panes.sort_by_key(|pane| pane.place != self.place);
                self.draft.focus = panes::focus_place(&self.panes, |pane| self.visible(pane));
            }
            Action::MovePane(forward) => {
                self.draft.focus = panes::move_focus(
                    &self.panes,
                    |pane| self.visible(pane),
                    self.draft.focus,
                    forward,
                );
            }
            Action::NextSeat => {
                self.team_index = (self.team_index + 1) % self.seats.len();
                self.read_panes(false);
            }
            Action::SelectCoordinator => self.select_coordinator(),
            Action::SelectRole => {
                if self.loading() {
                    self.message = Some(Notice::Label("herdr-picker-role-reading"));
                } else if let Some(pane) = self.panes.get(self.draft.focus) {
                    if let Some(team) = &mut self.team {
                        self.message = team
                            .toggle(pane, self.panes.iter().find(|pane| pane.source))
                            .map(Notice::Label);
                    } else if pane.vacancy().is_some() && pane.vacancy() == self.coordinator() {
                        self.message =
                            Some(Notice::Label("herdr-picker-create-choose-coordinator"));
                    } else if self.coordinator().is_none()
                        && pane
                            .vacancy()
                            .is_some_and(|binding| !binding.session.is_empty())
                    {
                        self.select_coordinator();
                    } else if pane
                        .vacancy()
                        .is_some_and(|binding| binding.local.is_some())
                        || self.draft.choice(pane).is_some()
                    {
                        let count = self
                            .draft
                            .formation
                            .as_ref()
                            .map_or(1, |file| file.roles.len() - 1);
                        self.draft.cycle(&self.panes, count);
                    } else {
                        self.message = pane.state.selection_help().map(Notice::Label);
                    }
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
) -> Option<PaneReadFailure> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let Some(source) = origin.pane.clone() else {
        return Some(PaneReadFailure::Message("herdr-picker-create-window"));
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
        Err(error) => {
            return Some(match error {
                super::PickerSnapshotError::TimedOut => PaneReadFailure::Timeout,
                _ => PaneReadFailure::Message(error.diagnostic()),
            });
        }
    };
    let Some(window) = snapshot
        .source_window()
        .map(str::to_owned)
        .filter(|window| expected.as_ref().is_none_or(|original| original == window))
    else {
        return Some(PaneReadFailure::SourceObservation);
    };
    let source_reports_agent = snapshot.source_reports_agent();
    let _ = send.send(Update::Window {
        id: window.clone(),
        has_agent: source_reports_agent,
    });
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
                Ok(Err(message)) => return Some(PaneReadFailure::Message(message)),
                Err(_) => return Some(PaneReadFailure::Timeout),
            };
            let _ = publish.send(targets);
            if source_reports_agent {
                backend
                    .read(source, window, team_index, deadline, send)
                    .await
            } else {
                backend.read_node(deadline, send).await
            }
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
                popup.message = Some(Notice::Label("herdr-picker-file-error"));
            }
        }
    }
    let mut subscription = JoinSet::new();
    if let Some(host) = &popup.host {
        let socket = host.socket_path();
        let (changes, receiver) = watch::channel(());
        popup.pane_changes = Some(receiver);
        subscription.spawn(async move {
            if let Ok(mut events) = subscribe_lifecycle(&socket).await {
                while events.event().await.is_ok() {
                    if changes.send(()).is_err() {
                        break;
                    }
                }
            }
        });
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

fn apply_team_page(
    directory: &mut Teams,
    more: bool,
    mut rows: Vec<TeamRow>,
    next: String,
    seats: &[Seat],
    team_index: usize,
) {
    let own = seats.get(team_index);
    if !more
        && let Some(seat) = own
        && !rows.iter().any(|row| row.team_id == seat.run_id)
    {
        rows.push(TeamRow {
            team_id: seat.run_id.clone(),
            team_name: seat.team_name.clone(),
            ..TeamRow::default()
        });
    }
    let mut names = std::collections::HashMap::new();
    for row in &rows {
        if let Some(node) = &row.coordinator_node_id {
            let name = names.entry(node.clone()).or_insert(None);
            if let Some(reported) = &row.coordinator_node_name
                && !reported.is_empty()
            {
                *name = Some(reported.clone());
            }
        }
    }
    directory.apply_page(
        more,
        rows,
        next,
        |row| &row.team_id,
        |rows| {
            for row in &mut *rows {
                if let Some(name) = row
                    .coordinator_node_id
                    .as_ref()
                    .and_then(|id| names.get(id))
                {
                    row.coordinator_node_name.clone_from(name);
                }
                row.seat_only = row.coordinator_node_id.is_none()
                    && seats.iter().any(|seat| seat.run_id == row.team_id);
            }
            sort_teams(rows, own.map(|seat| seat.run_id.as_str()));
        },
    );
}

fn sort_teams(rows: &mut [TeamRow], own: Option<&str>) {
    let own_group = rows
        .iter()
        .find(|row| Some(row.team_id.as_str()) == own)
        .map(|row| (row.coordinator_node_id.clone(), row.seat_only));
    let current = own_group
        .as_ref()
        .map(|(id, seat_only)| (id.as_deref(), *seat_only));
    let rank = |row: &TeamRow| match row.group() {
        group if Some(group) == current => 0,
        (Some(_), _) if row.coordinator_node_name.is_some() => 1,
        (Some(_), _) => 2,
        (None, true) => 3,
        (None, false) => 4,
    };
    rows.sort_by(|left, right| {
        rank(left)
            .cmp(&rank(right))
            .then_with(|| left.coordinator_node_name.cmp(&right.coordinator_node_name))
            .then_with(|| left.coordinator_node_id.cmp(&right.coordinator_node_id))
            .then_with(|| {
                (Some(right.team_id.as_str()) == own).cmp(&(Some(left.team_id.as_str()) == own))
            })
            .then_with(|| left.name().cmp(right.name()))
            .then_with(|| left.team_id.cmp(&right.team_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker_pane(window: &str, session: &str) -> Pane {
        Pane {
            node: "node".into(),
            id: "pane".into(),
            terminal: None,
            unobserved_member: None,
            window_id: Some(window.into()),
            session: session.into(),
            label: "Editor".into(),
            state: PaneState::Ready,
            binding: Some(Binding {
                node: "node".into(),
                pane: "pane".into(),
                session: session.into(),
                revision: session.to_owned() + "-review",
                local: Some(panes::LocalWindow {
                    source: "pane".into(),
                    window: window.into(),
                    terminal: Some(window.into()),
                }),
            }),
            activity: Activity::Unknown,
            agent: None,
            group: None,
            place: Place::Nearby,
            source: false,
        }
    }

    #[test]
    fn promoting_a_conversation_started_on_a_selected_window_clears_the_member_choice() {
        let mut draft = Draft::default();
        draft.cycle(&[picker_pane("original", "")], 1);
        let current = picker_pane("original", "conversation");
        assert!(!draft.reconcile(std::slice::from_ref(&current)));
        let binding = current.vacancy().unwrap();
        assert_eq!(draft.choice(&current), Some(0));

        draft.select_coordinator(binding);

        assert_eq!(draft.coordinator.as_ref(), Some(binding));
        assert!(draft.placements.is_empty(), "one window held two Roles");
    }

    #[test]
    fn a_reused_pane_number_does_not_select_the_original_member_for_removal() {
        assert_reused_pane_does_not_replace_seat(Some("original"), "", Some("new-conversation"));
    }

    #[test]
    fn a_reused_pane_number_does_not_replace_a_seat_after_session_attachment() {
        assert_reused_pane_does_not_replace_seat(
            None,
            "original-conversation",
            Some("new-conversation"),
        );
    }

    #[test]
    fn attached_seat_uses_one_row_when_its_conversation_is_observed() {
        assert_one_attached_seat_row(Some("original-conversation"), true);
        assert_one_attached_seat_row(Some("original-conversation"), false);
    }

    #[test]
    fn a_replacement_conversation_clears_the_reviewed_removal() {
        let mut original = picker_pane("terminal", "original");
        original.window_id = None;
        let observed = seat_rows(
            &[&original],
            picker_pane("terminal", "original"),
            Some("original"),
            true,
        );
        let current = seat_rows(
            &[&original],
            picker_pane("terminal", "replacement"),
            Some("replacement"),
            true,
        );
        let mut team = team_with_seat(&original);
        assert_eq!(team.toggle(&observed[0], None), None);
        let mut unidentified = picker_pane("terminal", "");
        unidentified.window_id = None;
        let missing = seat_rows(&[&original], unidentified, None, false);
        assert!(!team.reconcile(&[]));
        assert!(!team.reconcile(&missing));
        assert!(!team.reconcile(&observed));
        assert_eq!(team.mark(&observed[0]), Some(SeatMark::Remove));
        assert!(team.reconcile(&current));
        assert!(team.draft.removals.is_empty());
        assert_eq!(team.mark(current.last().unwrap()), Some(SeatMark::Changed));
    }

    #[test]
    fn a_removal_marked_on_an_unobserved_seat_survives_refresh() {
        let mut original = picker_pane("terminal", "original");
        original.window_id = None;
        let rows = seat_rows(&[&original], picker_pane("terminal", ""), None, false);
        let seat = rows.last().unwrap();
        let mut matching_window = seat.clone();
        matching_window.unobserved_member = None;
        assert_eq!(
            panes::restore_focus(&[matching_window, seat.clone()], |_| true, Some(seat)),
            1,
        );
        let mut team = team_with_seat(&original);
        assert_eq!(team.toggle(seat, None), None);
        assert!(!team.reconcile(&rows));
        assert_eq!(team.mark(seat), Some(SeatMark::Remove));
    }

    #[test]
    fn a_replacement_conversation_clears_the_reviewed_exchange() {
        let mut original = picker_pane("terminal", "original");
        original.window_id = None;
        let observed = seat_rows(
            &[&original],
            picker_pane("terminal", "original"),
            Some("original"),
            true,
        );
        let mut coordinator = picker_pane("lead-terminal", "lead");
        coordinator.id = "lead-pane".into();
        coordinator.binding.as_mut().unwrap().pane = coordinator.id.clone();
        let mut team = team_with_seat(&original);
        let mut lead = seated_member("lead", &coordinator);
        lead.is_coordinator = true;
        team.value.status.members.as_mut().unwrap().push(lead);
        assert_eq!(team.toggle(&observed[0], Some(&coordinator)), None);
        assert_eq!(team.toggle(&observed[0], Some(&coordinator)), None);
        assert!(team.draft.exchange.is_some());

        assert!(!team.reconcile(&[coordinator.clone(), observed[0].clone()]));
        let mut unidentified = picker_pane("terminal", "");
        unidentified.window_id = None;
        let mut missing = seat_rows(&[&original], unidentified, None, false);
        assert!(!team.reconcile(std::slice::from_ref(&coordinator)));
        missing.push(coordinator.clone());
        assert!(!team.reconcile(&missing));
        assert!(!team.reconcile(&[coordinator.clone(), observed[0].clone()]));
        assert_eq!(team.mark(&observed[0]), Some(SeatMark::Coordinator));
        assert_eq!(team.mark(&coordinator), Some(SeatMark::Member));
        let mut current = seat_rows(
            &[&original],
            picker_pane("terminal", "replacement"),
            Some("replacement"),
            true,
        );
        current.push(coordinator);
        assert!(team.reconcile(&current));
        assert!(team.draft.exchange.is_none());
        assert_eq!(team.mark(&current[1]), Some(SeatMark::Changed));
        assert_eq!(team.mark(&current[2]), None);
    }

    #[test]
    fn an_unprompted_codex_is_distinct_from_the_attached_seat() {
        assert_reused_pane_does_not_replace_seat(None, "original-conversation", None);
    }

    #[test]
    fn the_same_window_with_missing_adoption_displays_the_member_name() {
        assert_unconfirmed_window_displays_only_the_seat("original");
    }

    #[test]
    fn a_reused_window_number_displays_only_the_seat_until_adoption_is_known() {
        assert_unconfirmed_window_displays_only_the_seat("replacement");
        assert_reused_pane_does_not_replace_seat(
            None,
            "original-conversation",
            Some("new-conversation"),
        );
    }

    #[test]
    fn a_window_without_its_terminal_identity_displays_only_the_seat() {
        let original = picker_pane("original", "");
        let mut visible = picker_pane("original", "");
        visible.window_id = None;
        assert_only_the_seat_is_displayed(&original, visible);
    }

    #[test]
    fn two_seats_on_a_reused_window_number_keep_their_own_rows() {
        let seat = |session| {
            let mut pane = picker_pane("original", session);
            pane.window_id = None;
            pane
        };
        let (first, second) = (seat("first-conversation"), seat("second-conversation"));
        let rows = seat_rows(&[&first, &second], picker_pane("visible", ""), None, false);
        assert_eq!(rows.len(), 2, "an unconfirmed window added or hid a seat");

        assert_eq!(panes::restore_focus(&rows, |_| true, Some(&rows[1])), 1);
        for (row, member) in rows.iter().zip(["member", "second"]) {
            let mut team = team_with_seat(&first);
            let members = team.value.status.members.as_mut().unwrap();
            members.push(seated_member("second", &second));
            assert_eq!(team.toggle(row, None), None);
            assert_eq!(team.draft.removals.len(), 1);
            assert_eq!(team.draft.removals[0].member, member);
        }
    }

    #[test]
    fn a_seat_on_a_reused_window_keeps_the_earlier_seat_visible() {
        let mut earlier = picker_pane("original", "earlier-conversation");
        earlier.window_id = None;
        let later = picker_pane("visible", "");
        let mut unidentified = later.clone();
        unidentified.window_id = None;
        for visible in [later.clone(), unidentified] {
            for seats in [[&earlier, &later], [&later, &earlier]] {
                let rows = seat_rows(&seats, visible.clone(), None, false);
                assert_eq!(rows.len(), 2, "one seat replaced the other");
                for seat in seats {
                    assert!(rows.iter().any(|row| {
                        row.session == seat.session
                            && (row.window_id == seat.window_id || row.label == "Visible terminal")
                    }));
                }
            }
        }
    }

    fn assert_unconfirmed_window_displays_only_the_seat(window: &str) {
        let mut original = picker_pane("original", "original-conversation");
        original.window_id = None;
        assert_only_the_seat_is_displayed(&original, picker_pane(window, ""));
    }

    fn assert_only_the_seat_is_displayed(original: &Pane, visible: Pane) {
        let rows = seat_rows(&[original], visible, None, false);

        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].label, "Original seat",
            "an unconfirmed window supplied the seat's name"
        );
        assert_eq!(rows[0].window_id, original.window_id);
        assert!(rows[0].vacancy().is_none());
        assert!(matches!(rows[0].state, PaneState::Unavailable));
        assert_eq!(
            screen::window_name(
                &rows,
                &original.node,
                &original.id,
                original.window_id.as_deref(),
                &original.session,
            )
            .as_deref(),
            Some("Original seat")
        );
        let mut team = team_with_seat(original);
        assert_eq!(team.toggle(&rows[0], None), None);
        assert_eq!(team.draft.removals[0].member, "member");
        assert_eq!(team.mark(&rows[0]), Some(SeatMark::Remove));
    }

    fn seat_rows(
        seats: &[&Pane],
        visible: Pane,
        adopted: Option<&str>,
        verified: bool,
    ) -> Vec<Pane> {
        let data = PaneData {
            windows: vec![crate::picker::PickerWindow {
                id: visible.id.clone(),
                adopted: adopted.map(|session| (visible.id.clone(), Some(session.into()))),
                name: "Visible terminal".into(),
                group: String::new(),
                group_id: String::new(),
                nearby: true,
                activity: Activity::Unknown,
                agent: Some(crate::picker::PickerAgent::Codex),
                agent_reported: true,
                window_id: visible.window_id.clone(),
                repo_unverified: false,
            }],
            server_panes: vec![visible],
            verified,
            node: Some(seats[0].node.clone()),
        };
        data.displayed(
            data.node.as_deref(),
            None,
            seats
                .iter()
                .enumerate()
                .map(|(index, seat)| panes::UnobservedSeat {
                    member: if index == 0 { "member" } else { "second" },
                    node: &seat.node,
                    id: &seat.id,
                    window_id: seat.window_id.as_deref(),
                    session: &seat.session,
                    details: || ("Original seat".into(), Activity::Unknown),
                }),
        )
    }

    fn assert_one_attached_seat_row(adopted: Option<&str>, verified: bool) {
        let mut original = picker_pane("original", "original-conversation");
        original.window_id = None;
        let visible = picker_pane("original", "original-conversation");
        let rows = seat_rows(&[&original], visible, adopted, verified);

        assert_eq!(rows.len(), 1, "the same seat was displayed twice");
        assert_eq!(rows[0].vacancy().is_some(), verified);
        let expected_state = if verified {
            PaneState::Ready
        } else {
            PaneState::Unavailable
        };
        assert!(matches!(
            (&rows[0].state, expected_state),
            (PaneState::Ready, PaneState::Ready) | (PaneState::Unavailable, PaneState::Unavailable)
        ));
        assert_eq!(
            screen::window_name(&rows, &original.node, &original.id, None, &original.session)
                .as_deref(),
            Some("Visible terminal")
        );
        let mut team = team_with_seat(&original);
        assert_eq!(team.toggle(&rows[0], None), None);
        assert_eq!(team.draft.removals[0].member, "member");
        assert_eq!(team.mark(&rows[0]), Some(SeatMark::Remove));
    }

    fn assert_reused_pane_does_not_replace_seat(
        window_id: Option<&str>,
        session: &str,
        replacement_session: Option<&str>,
    ) {
        let mut original = picker_pane("original", session);
        original.window_id = window_id.map(str::to_owned);
        let replacement = picker_pane("replacement", replacement_session.unwrap_or_default());
        let rows = seat_rows(&[&original], replacement, replacement_session, true);
        assert_eq!(rows.len(), 2, "the replacement hid the original seat");
        let [replacement, original] = rows.as_slice() else {
            unreachable!()
        };
        assert_eq!(
            screen::window_name(
                &rows,
                &original.node,
                &original.id,
                original.window_id.as_deref(),
                session,
            ),
            Some("Original seat".into())
        );
        assert_eq!(
            screen::window_name(
                std::slice::from_ref(replacement),
                &original.node,
                &original.id,
                original.window_id.as_deref(),
                session,
            ),
            None,
            "the replacement name must not be shown for the original seat"
        );
        assert_eq!(panes::restore_focus(&rows, |_| true, Some(original),), 1,);
        let mut team = team_with_seat(original);

        assert_eq!(team.toggle(replacement, None), None);
        assert!(
            team.draft.removals.is_empty(),
            "a new window removed the old seat"
        );
        assert_eq!(
            team.draft.additions[0].local,
            replacement.vacancy().unwrap().local
        );
        assert_eq!(team.toggle(original, None), None);
        assert_eq!(team.draft.removals[0].member, "member");
        assert!(!team.reconcile(&rows));
        assert_eq!(team.mark(original), Some(SeatMark::Remove));
        assert_eq!(team.mark(replacement), Some(SeatMark::Member));
    }

    fn seated_member(id: &str, pane: &Pane) -> Member {
        Member {
            member_id: id.into(),
            role_id: "reviewer".into(),
            seat: Some(MemberPlace {
                node_id: pane.node.clone(),
                pane_id: pane.id.clone(),
                node_display_name: None,
                evidence: Some(SeatEvidence {
                    session: pane.session.clone(),
                    window: pane.window_id.clone(),
                    revision: None,
                }),
            }),
            ..Member::default()
        }
    }

    fn team_with_seat(original: &Pane) -> TeamView<()> {
        TeamView {
            value: Team {
                status: Status {
                    members: Some(vec![seated_member("member", original)]),
                    ..Status::default()
                },
                is_coordinator: true,
                can_add: true,
                token: (),
            },
            draft: SeatDraft::default(),
        }
    }

    #[test]
    fn team_directory_keeps_first_page_and_pins_own_team() {
        let seat = Seat {
            run_id: "own".into(),
            member_id: "member".into(),
            role: "reviewer".into(),
            team_name: Some("Own".into()),
        };
        let seats = [seat];
        let row = |id: &str| TeamRow {
            team_id: id.into(),
            team_name: None,
            coordinator_node_id: Some("node".into()),
            coordinator_node_name: Some("Machine".into()),
            ..TeamRow::default()
        };
        let mut directory = Teams::default();
        apply_team_page(
            &mut directory,
            false,
            vec![row("first")],
            "next".into(),
            &seats,
            0,
        );
        assert_eq!(
            directory
                .rows
                .iter()
                .map(|row| row.team_id.as_str())
                .collect::<Vec<_>>(),
            ["own", "first"]
        );
        assert_eq!(directory.next, "next");
        apply_team_page(
            &mut directory,
            true,
            vec![row("own"), row("second")],
            String::new(),
            &seats,
            0,
        );
        assert_eq!(
            directory
                .rows
                .iter()
                .filter(|row| row.team_id == "own")
                .count(),
            1
        );
        assert_eq!(
            directory.rows[directory.focus]
                .coordinator_node_name
                .as_deref(),
            Some("Machine")
        );
    }

    #[test]
    fn team_directory_sorts_groups_and_keeps_selection_by_id() {
        let row = |id: &str, name: &str, node: Option<(&str, Option<&str>)>| TeamRow {
            team_id: id.into(),
            team_name: Some(name.into()),
            coordinator_node_id: node.map(|(id, _)| id.into()),
            coordinator_node_name: node.and_then(|(_, name)| name.map(str::to_owned)),
            ..TeamRow::default()
        };
        let load = |directory: &mut Teams, remote_name| {
            let local = Some(("local", Some("Zulu")));
            let remote = Some(("remote", Some("Alpha")));
            directory.apply_page(
                false,
                vec![
                    row("remote-z", remote_name, remote),
                    row("vacant", "A vacant Team", None),
                    row("other", "A local Team", local),
                    row("unnamed", "A separate Team", Some(("id-only", None))),
                    row("own", "Z current Team", local),
                    row("remote-b", "B remote Team", remote),
                ],
                String::new(),
                |row| &row.team_id,
                |rows| sort_teams(rows, Some("own")),
            );
        };
        let mut directory = Teams::default();
        load(&mut directory, "Z remote Team");
        assert_eq!(
            directory
                .rows
                .iter()
                .map(|row| row.team_id.as_str())
                .collect::<Vec<_>>(),
            ["own", "other", "remote-b", "remote-z", "unnamed", "vacant"]
        );
        assert_eq!(directory.rows[directory.focus].team_id, "own");
        for expected in ["other", "remote-b", "remote-z"] {
            directory.move_focus(true);
            assert_eq!(directory.rows[directory.focus].team_id, expected);
        }
        load(&mut directory, "A renamed Team");
        assert_eq!(directory.focus, 2);
        assert_eq!(directory.rows[directory.focus].team_id, "remote-z");
        directory.move_focus(false);
        assert_eq!(directory.rows[directory.focus].team_id, "other");
    }

    #[test]
    fn partial_window_evidence_does_not_erase_reviewed_marks() {
        let pane = |name: &str| Pane {
            node: "node".into(),
            id: name.into(),
            terminal: None,
            unobserved_member: None,
            window_id: Some("window".into()),
            session: "conversation".into(),
            label: name.into(),
            state: PaneState::Ready,
            binding: Some(Binding {
                node: "node".into(),
                pane: name.into(),
                session: "conversation".into(),
                revision: "observed".into(),
                local: None,
            }),
            activity: Activity::Unknown,
            agent: None,
            group: None,
            place: Place::Nearby,
            source: false,
        };
        let mut occupied = pane("occupied");
        let mut vacant = pane("vacant");
        let member = Member {
            member_id: "member".into(),
            role_id: "review".into(),
            seat: Some(MemberPlace {
                node_id: occupied.node.clone(),
                pane_id: occupied.id.clone(),
                node_display_name: None,
                evidence: Some(SeatEvidence {
                    session: "conversation".into(),
                    revision: Some("observed".into()),
                    window: Some("window".into()),
                }),
            }),
            ..Member::default()
        };
        let mut team = TeamView {
            value: Team {
                status: Status {
                    members: Some(vec![member]),
                    ..Status::default()
                },
                is_coordinator: true,
                can_add: true,
                token: (),
            },
            draft: SeatDraft::default(),
        };
        assert_eq!(team.toggle(&occupied, None), None);
        assert_eq!(
            team.toggle(&occupied, None),
            Some("herdr-picker-exchange-unavailable"),
            "a promotion without the coordinator's window proof needs an explanation"
        );
        assert_eq!(team.mark(&occupied), None);
        assert_eq!(team.toggle(&occupied, None), None);
        assert_eq!(team.toggle(&vacant, None), None);

        fn evidence(team: &mut TeamView<()>) -> &mut SeatEvidence {
            team.value.status.members.as_mut().unwrap()[0]
                .seat
                .as_mut()
                .unwrap()
                .evidence
                .as_mut()
                .unwrap()
        }
        evidence(&mut team).revision = None;
        occupied.binding = None;
        occupied.state = PaneState::SessionChanged;
        vacant.binding = None;
        vacant.state = PaneState::RepoUnverified;
        assert!(
            !team.reconcile(&[occupied.clone(), vacant.clone()]),
            "an incomplete read was projected as a seat change"
        );
        assert_eq!(team.mark(&occupied), Some(SeatMark::Remove));
        assert_eq!(team.mark(&vacant), Some(SeatMark::Member));

        evidence(&mut team).session = "replacement".into();
        assert!(team.reconcile(&[occupied.clone(), vacant.clone()]));
        assert_eq!(team.mark(&occupied), Some(SeatMark::Changed));
        assert_eq!(team.mark(&vacant), Some(SeatMark::Member));
        assert!(team.reconcile(&[occupied]));
        assert!(
            team.draft.additions.is_empty(),
            "a vanished row kept its mark"
        );
    }

    #[derive(Default)]
    struct CreationFixture {
        submitted: std::sync::Mutex<Vec<String>>,
        lookups: std::sync::Mutex<Vec<String>>,
        unread: std::sync::atomic::AtomicBool,
        refuse: bool,
    }

    impl Backend for CreationFixture {
        type Enrolled = ();
        type Team = ();
        type Addition = ();
        type Closure = ();
        type Lookup = String;

        async fn settings_details(&self) -> SettingsDetails {
            SettingsDetails::default()
        }
        fn node_registered(&self) -> Result<(), &'static str> {
            Ok(())
        }
        fn parse(_: &str) -> io::Result<Formation> {
            Ok(Formation {
                roles: vec!["lead".into(), "review".into(), "verify".into()],
                coordinator: "lead".into(),
            })
        }
        fn standard_formation(_: &str) -> Option<String> {
            Some("fixture".into())
        }
        fn valid_name(_: &str) -> bool {
            true
        }
        fn communication(&self, _: Option<&Path>) -> String {
            "en".into()
        }
        async fn resolve(&self) -> Result<Vec<Target>, &'static str> {
            Ok(Vec::new())
        }
        async fn read(
            &self,
            _: String,
            _: String,
            _: usize,
            _: Instant,
            _: &tokio::sync::mpsc::UnboundedSender<Update<(), ()>>,
        ) -> Option<PaneReadFailure> {
            None
        }
        async fn read_node(
            &self,
            _: Instant,
            _: &tokio::sync::mpsc::UnboundedSender<Update<(), ()>>,
        ) -> Option<PaneReadFailure> {
            None
        }
        async fn node_page(&self, _: String) -> Result<(Vec<TeamRow>, String), &'static str> {
            Ok((Vec::new(), String::new()))
        }
        async fn page(
            &self,
            _: &str,
            _: &str,
            _: String,
        ) -> Result<(Vec<TeamRow>, String), &'static str> {
            unreachable!()
        }
        async fn detail(&self, _: &str, _: &str, _: &str) -> Result<Status, &'static str> {
            unreachable!()
        }
        fn addition(&self, _: &(), _: &mut [AdditionRow], _: bool) -> Option<()> {
            unreachable!()
        }
        async fn confirm(
            &self,
            _: &(),
            _: &(),
            _: AdditionAction,
        ) -> Result<Option<String>, WriteError> {
            unreachable!()
        }
        async fn adjust(
            &self,
            _: &(),
            _: &SeatChanges,
            _: Option<&()>,
            _: &str,
            _: bool,
        ) -> Result<AdjustmentOutcome, WriteError> {
            unreachable!()
        }
        fn adjustment_id(&self) -> String {
            unreachable!()
        }
        async fn seat_roles(&self, _: &(), _: &()) -> Option<Vec<(String, String)>> {
            unreachable!()
        }
        async fn review_closure(&self, _: &(), _: &()) -> Option<ClosureReview<()>> {
            unreachable!()
        }
        async fn close(&self, _: &(), _: &(), _: bool) -> Result<ClosureResult, CloseError> {
            unreachable!()
        }

        async fn create(&self, intent: &Intent) -> Result<Outcome<String>, CreateError> {
            if self
                .unread
                .swap(false, std::sync::atomic::Ordering::Relaxed)
            {
                return Err(CreateError::NotSent(
                    reads::BackendNotice::CreationUnchecked.label(),
                ));
            }
            self.submitted.lock().unwrap().push(intent.name.clone());
            if self.refuse {
                return Err(CreateError::ReviewAgain("herdr-picker-create-refused"));
            }
            Ok(Outcome::Unknown {
                run_id: "run:original".into(),
                lookup: "creation:original".into(),
            })
        }

        async fn lookup(&self, pending: &String) -> Option<Creation> {
            let mut lookups = self.lookups.lock().unwrap();
            lookups.push(pending.clone());
            (lookups.len() > 1).then(|| Creation {
                team_name: "fixture".into(),
                run_id: "run:original".into(),
                formation_notice_status: None,
            })
        }
    }

    fn creation_popup(refuse: bool) -> Popup<CreationFixture> {
        let mut popup = Popup::start(
            CreationFixture {
                refuse,
                ..Default::default()
            },
            None,
            str::to_owned,
        );
        popup.draft.name = "fixture".into();
        let mut source = picker_pane("source-window", "source-session");
        source.source = true;
        popup.panes.push(source);
        popup.button = Some(Button::Confirm);
        popup
    }

    #[tokio::test]
    async fn a_creation_draft_preserves_roles_across_tabs_and_can_be_dismissed() {
        let mut popup = creation_popup(false);
        popup.button = None;
        let mut candidate = picker_pane("candidate-window", "candidate-session");
        candidate.id = "candidate".into();
        candidate.binding.as_mut().unwrap().pane = candidate.id.clone();
        let mut unavailable = picker_pane("unavailable-window", "unavailable-session");
        unavailable.id = "unavailable".into();
        unavailable.binding = None;
        popup.panes.extend([candidate, unavailable]);
        popup.draft.formation = Some(CreationFixture::parse("").unwrap());

        popup.draft.focus = 2;
        popup.key(KeyCode::Char(' ')).await;
        assert!(popup.draft.placements.is_empty());
        popup.draft.focus = 1;
        for expected in [Some(0), Some(1), None, Some(0)] {
            popup.key(KeyCode::Char(' ')).await;
            assert_eq!(popup.draft.choice(&popup.panes[1]), expected);
        }
        for tab in [Tab::Teams, Tab::Settings, Tab::Picker] {
            popup.key(KeyCode::Right).await;
            assert!(popup.tab == tab);
        }
        popup.key(KeyCode::Tab).await;
        popup.key(KeyCode::Enter).await;
        let intent = popup.review.as_ref().unwrap();
        assert_eq!(
            intent
                .seats
                .iter()
                .map(|seat| seat.role.as_str())
                .collect::<Vec<_>>(),
            ["lead", "review"]
        );
        assert_eq!(intent.seats[1].binding.pane, "candidate");
        popup.key(KeyCode::Esc).await;
        assert!(popup.review.is_none());
        assert!(popup.backend.submitted.lock().unwrap().is_empty());
    }

    /// One complete reading of the window that the user marked.
    #[derive(Clone, Copy, Debug)]
    enum Reading {
        /// The adopted terminal is seatable before the agent reports a conversation.
        Opened,
        /// The Server knows the conversation, but the Worker has not resolved it.
        Unresolved,
        /// Neither side reports an address other than the Herdr window.
        Missing,
        Conversation(&'static str),
        NewRevision,
        HerdrAddress,
    }

    fn read_chosen_window(popup: &mut Popup<CreationFixture>, terminal: &str, reading: Reading) {
        let (address, session, resolved, revision) = match reading {
            Reading::Opened => ("tty", "", Some(""), "opened"),
            Reading::Unresolved => ("tty", "talk", None, "resolved"),
            Reading::Missing => ("", "", None, ""),
            Reading::Conversation(session) => ("tty", session, Some(session), "resolved"),
            Reading::NewRevision => ("tty", "talk", Some("talk"), "renewed"),
            Reading::HerdrAddress => ("chosen", "talk", Some("talk"), "addressed"),
        };
        let window = |id: &str, terminal: &str| crate::picker::PickerWindow {
            adopted: None,
            id: id.into(),
            name: id.into(),
            group: String::new(),
            group_id: String::new(),
            nearby: true,
            activity: Activity::Unknown,
            agent: Some(crate::picker::PickerAgent::Claude),
            agent_reported: true,
            window_id: Some(terminal.into()),
            repo_unverified: false,
        };
        let mut chosen = window("chosen", terminal);
        chosen.adopted = resolved.map(|session| {
            let session = (!session.is_empty()).then(|| session.to_owned());
            (address.to_owned(), session)
        });
        let mut source = window("source", "source-terminal");
        source.adopted = Some(("source".into(), Some("source-talk".into())));
        let mut observed = vec![
            panes::ObservedPane {
                node: "node".into(),
                pane: "source".into(),
                window: Some("source-terminal".into()),
                session: "source-talk".into(),
                binding_revision: Some("source-revision".into()),
                freshness: panes::ObservationFreshness::Current,
                ..Default::default()
            }
            .into_row(true),
        ];
        observed.extend((!address.is_empty()).then(|| {
            panes::ObservedPane {
                node: "node".into(),
                pane: address.into(),
                window: Some(
                    if address == "tty" {
                        "tty-window"
                    } else {
                        terminal
                    }
                    .into(),
                ),
                session: session.into(),
                binding_revision: Some(revision.into()),
                freshness: panes::ObservationFreshness::Current,
                ..Default::default()
            }
            .into_row(true)
        }));
        popup.update_panes(Update::Windows(vec![source, chosen], true));
        popup.update_panes(Update::Panes("node".into(), observed));
        popup.update_panes(Update::Finished(None));
    }

    fn chosen(popup: &Popup<CreationFixture>) -> Pane {
        popup
            .panes
            .iter()
            .find(|pane| pane.label == "chosen")
            .unwrap()
            .clone()
    }

    fn popup_with_an_opened_window(team: bool) -> Popup<CreationFixture> {
        let mut popup = creation_popup(false);
        popup.button = None;
        popup.origin.pane = Some("source".into());
        if team {
            let mut lead = picker_pane("lead-window", "lead-session");
            lead.id = "lead".into();
            popup.team = Some(team_with_seat(&lead));
        } else {
            popup.draft.formation = Some(CreationFixture::parse("").unwrap());
        }
        read_chosen_window(&mut popup, "terminal", Reading::Opened);
        popup.draft.focus = popup
            .panes
            .iter()
            .position(|pane| pane.label == "chosen")
            .unwrap();
        popup
    }

    /// Return the selected binding and whether the row displays the selection.
    fn selection(popup: &Popup<CreationFixture>) -> Option<Binding> {
        if let Some(team) = &popup.team {
            let binding = team.draft.additions.first().cloned();
            assert!(
                team.draft.additions.len() < 2,
                "one window was marked twice"
            );
            assert_eq!(
                binding.is_some(),
                team.mark(&chosen(popup)) == Some(SeatMark::Member),
                "the row disagrees with the pending addition"
            );
            return binding;
        }
        assert!(
            popup.draft.placements.len() < 2,
            "one window held two Roles"
        );
        popup
            .draft
            .placements
            .first()
            .map(|(binding, _)| binding.clone())
    }

    #[tokio::test]
    async fn a_mark_on_a_just_opened_window_survives_every_later_detail() {
        use Reading::{Conversation, HerdrAddress, Missing, NewRevision, Opened, Unresolved};

        let mut failures = Vec::new();
        for team in [true, false] {
            for order in [
                vec![Opened],
                vec![Conversation("talk")],
                vec![HerdrAddress],
                vec![Conversation("talk"), NewRevision],
                vec![Conversation("talk"), HerdrAddress],
                vec![Conversation("talk"), NewRevision, HerdrAddress],
                vec![HerdrAddress, Conversation("talk")],
                vec![HerdrAddress, Conversation("talk"), NewRevision],
                vec![Unresolved, Conversation("talk")],
                vec![Missing, Conversation("talk")],
                vec![Missing, HerdrAddress],
                vec![Conversation("talk"), Unresolved, HerdrAddress],
                vec![Conversation("talk"), Missing, NewRevision],
            ] {
                let mut popup = popup_with_an_opened_window(team);
                popup.key(KeyCode::Char(' ')).await;
                assert!(selection(&popup).is_some(), "Space did not mark the window");
                for reading in &order {
                    read_chosen_window(&mut popup, "terminal", *reading);
                    if selection(&popup).is_none() {
                        failures.push(format!("team={team} {order:?} lost it at {reading:?}"));
                        break;
                    }
                }
                if selection(&popup).is_none() {
                    continue;
                }
                assert_eq!(
                    selection(&popup).as_ref(),
                    chosen(&popup).vacancy(),
                    "{order:?} would submit outdated evidence"
                );
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[tokio::test]
    async fn a_mark_added_after_the_window_settles_stays() {
        use Reading::{Conversation, HerdrAddress, NewRevision};

        for team in [true, false] {
            for (settled, later) in [
                (Conversation("talk"), NewRevision),
                (Conversation("talk"), HerdrAddress),
                (HerdrAddress, Conversation("talk")),
            ] {
                let mut popup = popup_with_an_opened_window(team);
                read_chosen_window(&mut popup, "terminal", settled);
                popup.key(KeyCode::Char(' ')).await;
                assert!(selection(&popup).is_some(), "{settled:?} refused Space");
                read_chosen_window(&mut popup, "terminal", later);
                assert!(selection(&popup).is_some(), "{later:?} cleared the mark");
            }
        }
    }

    #[tokio::test]
    async fn a_replaced_window_or_conversation_still_clears_its_mark() {
        use Reading::{Conversation, HerdrAddress, Missing, Opened};

        for team in [true, false] {
            for (before, terminal, after) in [
                (Opened, "another-terminal", Conversation("talk")),
                (Opened, "another-terminal", HerdrAddress),
                (
                    Conversation("talk"),
                    "another-terminal",
                    Conversation("talk"),
                ),
                (
                    Conversation("talk"),
                    "terminal",
                    Conversation("another talk"),
                ),
                (Conversation("talk"), "terminal", Opened),
            ] {
                for gap in [false, true] {
                    let mut popup = popup_with_an_opened_window(team);
                    read_chosen_window(&mut popup, "terminal", before);
                    popup.key(KeyCode::Char(' ')).await;
                    assert!(selection(&popup).is_some());
                    if gap {
                        read_chosen_window(&mut popup, "terminal", Missing);
                    }
                    read_chosen_window(&mut popup, terminal, after);
                    assert!(
                        selection(&popup).is_none(),
                        "team={team} gap={gap} {before:?} kept its mark on {terminal} {after:?}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn focus_stays_on_a_window_when_its_adopted_address_arrives() {
        let mut popup = creation_popup(false);
        popup.button = None;
        popup.origin.pane = Some("source".into());
        let windows = ["source", "chosen"].map(|id| crate::picker::PickerWindow {
            adopted: None,
            id: id.into(),
            name: id.into(),
            group: String::new(),
            group_id: String::new(),
            nearby: true,
            activity: Activity::Unknown,
            agent: None,
            agent_reported: true,
            window_id: Some(format!("{id}-terminal")),
            repo_unverified: false,
        });
        popup.update_panes(Update::Windows(windows.to_vec(), false));
        popup.key(KeyCode::Down).await;
        assert_eq!(popup.panes[popup.draft.focus].label, "chosen");

        let adopted = windows.clone().map(|mut window| {
            window.adopted = Some((format!("{}-adopted", window.id), None));
            window
        });
        popup.update_panes(Update::Windows(adopted.to_vec(), true));
        let observed = ["source", "chosen"].map(|id| Pane {
            node: "node".into(),
            id: format!("{id}-adopted"),
            ..Pane::default()
        });
        popup.update_panes(Update::Panes("node".into(), observed.to_vec()));
        assert_eq!(popup.panes[popup.draft.focus].label, "chosen");

        let mut replaced = adopted;
        replaced[1].window_id = Some("another-terminal".into());
        replaced[1].adopted = Some(("another-adopted".into(), None));
        popup.update_panes(Update::Windows(replaced.to_vec(), true));
        assert_eq!(popup.panes[popup.draft.focus].label, "source");
    }

    #[tokio::test]
    async fn a_creation_draft_follows_a_newer_revision_of_the_same_window() {
        let mut popup = creation_popup(false);
        popup.button = None;
        let source = popup.panes[0].clone();
        popup.origin.pane = Some(source.id.clone());
        let mut candidate = picker_pane("candidate-window", "candidate-session");
        candidate.id = "candidate".into();
        let binding = candidate.binding.as_mut().unwrap();
        binding.pane = candidate.id.clone();
        binding.local.as_mut().unwrap().source = candidate.id.clone();
        let windows = [&source, &candidate].map(|pane| crate::picker::PickerWindow {
            id: pane.id.clone(),
            adopted: Some((pane.id.clone(), Some(pane.session.clone()))),
            name: pane.label.clone(),
            group: String::new(),
            group_id: String::new(),
            nearby: true,
            activity: Activity::Unknown,
            agent: None,
            agent_reported: true,
            window_id: pane.window_id.clone(),
            repo_unverified: false,
        });
        popup.update_panes(Update::Windows(windows.to_vec(), true));
        let observed = vec![source, candidate];
        popup.update_panes(Update::Panes("node".into(), observed.clone()));
        popup.key(KeyCode::Down).await;
        popup.key(KeyCode::Char(' ')).await;
        assert_eq!(
            popup.draft.placements,
            [(observed[1].vacancy().unwrap().clone(), 0)]
        );

        popup.update_panes(Update::Panes("node".into(), observed.clone()));
        assert_eq!(popup.draft.placements.len(), 1);
        let mut updated = observed;
        updated[1].binding.as_mut().unwrap().revision = "updated-revision".into();
        let current = updated[1].vacancy().unwrap().clone();
        popup.update_panes(Update::Panes("node".into(), updated));

        assert_eq!(popup.panes[popup.draft.focus].vacancy(), Some(&current));
        assert_eq!(popup.draft.placements, [(current, 0)]);
        assert_eq!(popup.message, None);
        assert!(popup.backend.submitted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_creation_review_survives_a_window_check_that_timed_out() {
        let mut popup = creation_popup(false);
        popup.backend = Arc::new(CreationFixture {
            unread: true.into(),
            ..Default::default()
        });
        popup.key(KeyCode::Enter).await;
        popup.key(KeyCode::Enter).await;
        assert_eq!(
            popup.message,
            Some(Notice::Label("herdr-picker-create-unchecked"))
        );
        assert!(popup.review.is_some(), "an unsent Team lost its review");
        assert!(popup.backend.submitted.lock().unwrap().is_empty());

        popup.key(KeyCode::Enter).await;
        assert_eq!(*popup.backend.submitted.lock().unwrap(), ["fixture"]);
        assert!(popup.review.is_none() && popup.outcome.is_some());
    }

    #[tokio::test]
    async fn background_reads_leave_an_open_creation_review_alone() {
        for failure in [Some(PaneReadFailure::Timeout), None] {
            let mut popup = creation_popup(false);
            popup.key(KeyCode::Enter).await;
            popup.background_updates = Some(Vec::new());
            popup.update_panes(Update::Panes("node".into(), Vec::new()));
            popup.update_panes(Update::Finished(failure));
            assert!(popup.review.is_some(), "{failure:?} closed the review");
            popup.key(KeyCode::Enter).await;
            assert_eq!(*popup.backend.submitted.lock().unwrap(), ["fixture"]);
        }
    }

    #[tokio::test]
    async fn refreshing_leaves_a_creation_review_for_the_window_list() {
        let mut popup = creation_popup(false);
        popup.key(KeyCode::Enter).await;
        popup.key(KeyCode::Char('r')).await;
        assert!(popup.review.is_none() && popup.pane_load.is_some());
        assert_eq!(popup.draft.name, "fixture");
        assert!(popup.backend.submitted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_refused_creation_requires_another_review_before_submitting_again() {
        let mut popup = creation_popup(true);
        popup.key(KeyCode::Enter).await;
        assert!(popup.review.is_some());
        assert!(popup.backend.submitted.lock().unwrap().is_empty());
        popup.key(KeyCode::Enter).await;
        assert_eq!(
            popup.message,
            Some(Notice::Label("herdr-picker-create-refused"))
        );
        assert!(popup.review.is_none());
        popup.key(KeyCode::Char('c')).await;
        popup.key(KeyCode::Enter).await;
        assert!(popup.review.is_some());
        assert_eq!(*popup.backend.submitted.lock().unwrap(), ["fixture"]);
        assert!(popup.backend.lookups.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_uncertain_creation_looks_up_the_original_request_without_resubmitting() {
        let mut popup = creation_popup(false);
        popup.key(KeyCode::Enter).await;
        assert!(popup.backend.submitted.lock().unwrap().is_empty());
        popup.key(KeyCode::Enter).await;
        assert!(
            matches!(&popup.outcome, Some(Outcome::Unknown { run_id, .. }) if run_id == "run:original")
        );
        popup.key(KeyCode::Enter).await;
        assert!(matches!(popup.outcome, Some(Outcome::Unknown { .. })));
        popup.key(KeyCode::Enter).await;
        assert!(
            matches!(&popup.outcome, Some(Outcome::Created { result, .. }) if result.run_id == "run:original")
        );
        assert_eq!(*popup.backend.submitted.lock().unwrap(), ["fixture"]);
        assert_eq!(
            *popup.backend.lookups.lock().unwrap(),
            ["creation:original", "creation:original"]
        );
    }

    #[tokio::test]
    async fn pending_window_read_does_not_swallow_role_keys() {
        let (_release, held) = tokio::sync::oneshot::channel::<()>();
        let mut read = Some(Updates::start(|updates| async move {
            updates.send(PaneState::Unavailable).unwrap();
            let _ = held.await;
        }));
        assert!(read.as_mut().unwrap().next().await == PaneState::Unavailable);
        let controls = || Controls {
            tab: Tab::Picker,
            panel: Panel::Windows,
            loading: pane_keys_blocked(&read, true),
            seated: true,
            multiple_seats: false,
            dismissible: false,
            button: None,
        };
        assert!(matches!(
            controls().action(KeyCode::Char('n'), &mut None),
            Action::None
        ));
        assert!(matches!(
            controls().action(KeyCode::Char(' '), &mut None),
            Action::SelectRole
        ));
        let initial = Controls {
            loading: pane_keys_blocked(&read, false),
            ..controls()
        };
        assert!(
            !matches!(initial.action(KeyCode::Char(' '), &mut None), Action::None),
            "the initial read swallowed Space without an explanation"
        );
        assert!(matches!(
            controls().action(KeyCode::Enter, &mut None),
            Action::None
        ));
    }
}
