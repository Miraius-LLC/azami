use std::{future::Future, io, path::Path, sync::Arc};

use super::{
    PickerWindow,
    panes::{Binding, Pane},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formation {
    pub roles: Vec<String>,
    pub coordinator: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Placement {
    pub role: String,
    pub member: String,
    pub binding: Binding,
}

/// Why a reviewed Team was not created.
#[derive(Debug)]
pub enum CreateError {
    /// Nothing reached the Server, so the same review can be confirmed again.
    NotSent(&'static str),
    /// The selection must be reviewed again.
    ReviewAgain(&'static str),
}

#[derive(Debug)]
pub struct Intent {
    pub formation: Formation,
    pub formation_toml: String,
    pub name: String,
    pub seats: Vec<Placement>,
    pub communication: String,
}

#[derive(Default)]
pub struct Settings {
    pub endpoint: Option<String>,
    pub endpoint_source: Option<String>,
    pub language_source: Option<String>,
    pub delivery_overrides: bool,
}

#[derive(Default)]
pub struct SettingsDetails {
    pub config: Option<Settings>,
    pub registration: Option<Result<(), &'static str>>,
    pub node: NodeName,
    pub worker: Option<WorkerSettings>,
    pub agents: Vec<AgentSettings>,
}

#[derive(Default)]
pub enum NodeName {
    Named(String),
    Unset,
    #[default]
    Unavailable,
}

pub struct WorkerSettings {
    pub state: WorkerState,
    pub login_start: Option<bool>,
    pub restart_after_failure: Option<bool>,
    pub version: Option<String>,
    pub selected_upgrade: Option<String>,
}

pub enum WorkerState {
    Ready,
    Preparing,
    Stopped,
    Unconfigured,
    Unavailable,
}

impl WorkerState {
    /// Display the Worker's reported service state.
    pub fn from_status(installed: bool, running: bool, ready: Option<bool>) -> Self {
        match (installed, running, ready) {
            (false, false, _) => Self::Unconfigured,
            (_, false, _) => Self::Stopped,
            (_, _, Some(true)) => Self::Ready,
            (_, _, Some(false)) => Self::Preparing,
            (_, _, None) => Self::Unavailable,
        }
    }
}

pub struct AgentSettings {
    pub name: String,
    pub hooks: IntegrationState,
    pub skills: IntegrationState,
    pub agent: &'static str,
}

#[derive(Clone, Copy)]
pub enum IntegrationState {
    Current,
    NeedsUpdate,
    Disabled,
    Missing,
    Unavailable,
}

impl IntegrationState {
    /// Interpret the stable receipt-hook status code reported by Azami.
    pub fn from_hook_status(status: &str) -> Self {
        match status {
            "configured" => Self::Current,
            "not_configured" => Self::Missing,
            "needs_update" => Self::NeedsUpdate,
            _ => Self::Unavailable,
        }
    }

    /// Choose the displayed skill status for one agent.
    pub fn from_skills<'a>(mut entries: impl Iterator<Item = (&'a str, bool)> + Clone) -> Self {
        if entries.clone().any(|(_, disabled)| disabled) {
            Self::Disabled
        } else if entries.clone().all(|(state, _)| state == "absent") {
            Self::Missing
        } else if entries.all(|(state, _)| state == "current") {
            Self::Current
        } else {
            Self::NeedsUpdate
        }
    }
}

#[derive(Default)]
pub struct TeamRow {
    pub team_id: String,
    pub team_name: Option<String>,
    pub coordinator_node_id: Option<String>,
    pub coordinator_node_name: Option<String>,
    pub seat_only: bool,
}

impl TeamRow {
    pub(super) fn group(&self) -> (Option<&str>, bool) {
        (self.coordinator_node_id.as_deref(), self.seat_only)
    }

    pub(super) fn name(&self) -> &str {
        self.team_name.as_deref().unwrap_or(&self.team_id)
    }
}

pub struct Seat {
    pub run_id: String,
    pub member_id: String,
    pub role: String,
    pub team_name: Option<String>,
}

#[derive(Default)]
pub struct Status {
    pub run_id: String,
    pub team_name: Option<String>,
    pub seated_roles: u64,
    pub activity_visible: bool,
    pub members: Option<Vec<Member>>,
    pub vacant_role_ids: Vec<String>,
    pub open_assignments: u64,
    pub close_unresolved_input: bool,
    pub close_input_member: Option<String>,
}

impl Status {
    /// Present the Team summary available through enrollment without Member activity.
    pub fn from_enrolled_team(
        run_id: String,
        team_name: String,
        roles: impl IntoIterator<Item = (String, Option<String>, bool)>,
    ) -> Self {
        let mut members = Vec::new();
        let mut vacant_role_ids = Vec::new();
        for (role_id, member_id, is_coordinator) in roles {
            if let Some(member_id) = member_id {
                members.push(Member {
                    member_id,
                    role_id,
                    is_coordinator,
                    ..Member::default()
                });
            } else {
                vacant_role_ids.push(role_id);
            }
        }
        Self {
            run_id,
            team_name: Some(team_name),
            seated_roles: members.len() as u64,
            members: Some(members),
            vacant_role_ids,
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub struct Member {
    pub member_id: String,
    pub role_id: String,
    pub is_coordinator: bool,
    pub seat: Option<MemberPlace>,
    pub activity: super::terminal::MemberActivity,
    pub open_tasks: Vec<OpenTask>,
}

pub struct MemberPlace {
    pub node_id: String,
    pub pane_id: String,
    pub node_display_name: Option<String>,
    pub evidence: Option<SeatEvidence>,
}

impl MemberPlace {
    pub(super) fn window_id(&self) -> Option<&str> {
        self.evidence.as_ref()?.window.as_deref()
    }

    pub(super) fn session(&self) -> &str {
        self.evidence
            .as_ref()
            .map_or("", |proof| proof.session.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SeatEvidence {
    pub session: String,
    pub window: Option<String>,
    pub revision: Option<String>,
}

pub struct OpenTask {
    pub summary: Option<String>,
    pub has_result: bool,
}

pub struct ClosureResult {
    pub closure_notices_reported: Option<bool>,
    pub unconfirmed_notice_roles: Vec<String>,
    pub notice_roles_without_window: Vec<String>,
    pub notice_roles_over_capacity: Vec<String>,
}

pub enum CloseError {
    Changed(String),
    Refused(String),
    Unknown,
}

pub struct ClosureReview<T> {
    pub status: Status,
    pub approved: bool,
    pub seats_changed: bool,
    pub token: T,
}

impl<T> ClosureReview<T> {
    pub fn can_close(&self) -> bool {
        !self.seats_changed && self.approved
    }
}

pub struct Creation {
    pub team_name: String,
    pub run_id: String,
    pub formation_notice_status: Option<String>,
}

pub enum Outcome<T> {
    Created { result: Creation, lookup: T },
    Unknown { run_id: String, lookup: T },
}

pub struct AdditionRow {
    pub role: String,
    pub binding: Binding,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub struct SeatedMember {
    pub member: String,
    pub role: String,
    pub node: String,
    pub pane: String,
    pub evidence: SeatEvidence,
    #[serde(skip)]
    pub binding: Option<Binding>,
    #[serde(skip)]
    pub(super) observed: bool,
}

#[derive(Default, serde::Serialize)]
pub struct SeatChanges {
    pub removals: Vec<SeatedMember>,
    pub exchange: Option<[SeatedMember; 2]>,
}

impl SeatChanges {
    pub fn is_empty(&self) -> bool {
        self.removals.is_empty() && self.exchange.is_none()
    }

    pub fn reviewed(&self) -> impl Iterator<Item = &SeatedMember> {
        self.removals.iter().chain(self.exchange.iter().flatten())
    }
}

pub enum AdditionAction {
    Submit { attempted: bool },
    RefreshNotice,
}

pub struct WriteError {
    pub review_again: bool,
    pub title: Option<&'static str>,
    pub message: Option<String>,
    pub next_commands: Vec<String>,
}

pub enum AdjustmentOutcome {
    Applied,
    Unknown,
}

pub struct Source<E> {
    pub node: String,
    pub pane: String,
    pub session: String,
    pub token: E,
}

impl<E> Source<E> {
    pub fn is_source(&self, binding: &Binding) -> bool {
        self.node == binding.node && self.pane == binding.pane && self.session == binding.session
    }
}

pub struct Team<T> {
    pub status: Status,
    pub can_add: bool,
    pub is_coordinator: bool,
    pub token: T,
}

pub enum Update<E, T> {
    Window { id: String, has_agent: bool },
    Windows(Vec<PickerWindow>, bool),
    Enrolled(Option<Arc<Source<E>>>),
    Panes(String, Vec<Pane>),
    Seats(Vec<Seat>),
    Team(Box<Team<T>>),
    Finished(Option<super::reads::PaneReadFailure>),
}

pub struct Target {
    pub source: String,
    pub adopted: String,
    pub session: Option<String>,
    pub window: Option<String>,
}

/// Executable-provided operations for this bundled popup only.
pub trait Backend: Send + Sync + 'static {
    type Enrolled: Send + Sync + 'static;
    type Team: Send + Sync + 'static;
    type Addition;
    type Closure;
    type Lookup;

    fn settings_details(&self) -> impl Future<Output = SettingsDetails>;
    fn node_registered(&self) -> Result<(), &'static str>;
    fn parse(source: &str) -> io::Result<Formation>;
    fn standard_formation(name: &str) -> Option<String>;
    fn valid_name(name: &str) -> bool;
    fn communication(&self, directory: Option<&Path>) -> String;
    fn resolve(&self) -> impl Future<Output = Result<Vec<Target>, &'static str>>;
    fn read(
        &self,
        source: String,
        window: String,
        team_index: usize,
        deadline: tokio::time::Instant,
        updates: &tokio::sync::mpsc::UnboundedSender<Update<Self::Enrolled, Self::Team>>,
    ) -> impl Future<Output = Option<super::reads::PaneReadFailure>>;
    fn read_node(
        &self,
        deadline: tokio::time::Instant,
        updates: &tokio::sync::mpsc::UnboundedSender<Update<Self::Enrolled, Self::Team>>,
    ) -> impl Future<Output = Option<super::reads::PaneReadFailure>>;
    fn node_page(
        &self,
        page: String,
    ) -> impl Future<Output = Result<(Vec<TeamRow>, String), &'static str>>;
    fn page(
        &self,
        source: &str,
        window: &str,
        page: String,
    ) -> impl Future<Output = Result<(Vec<TeamRow>, String), &'static str>>;
    fn detail(
        &self,
        source: &str,
        window: &str,
        team: &str,
    ) -> impl Future<Output = Result<Status, &'static str>>;
    fn addition(
        &self,
        team: &Self::Team,
        rows: &mut [AdditionRow],
        new_roles: bool,
    ) -> Option<Self::Addition>;
    fn confirm(
        &self,
        team: &Self::Team,
        addition: &Self::Addition,
        action: AdditionAction,
    ) -> impl Future<Output = Result<Option<String>, WriteError>>;
    fn adjust(
        &self,
        team: &Self::Team,
        changes: &SeatChanges,
        additions: Option<&Self::Addition>,
        command: &str,
        lookup: bool,
    ) -> impl Future<Output = Result<AdjustmentOutcome, WriteError>>;
    fn adjustment_id(&self) -> String;
    fn seat_roles(
        &self,
        team: &Self::Team,
        enrolled: &Self::Enrolled,
    ) -> impl Future<Output = Option<Vec<(String, String)>>>;
    fn review_closure(
        &self,
        team: &Self::Team,
        enrolled: &Self::Enrolled,
    ) -> impl Future<Output = Option<ClosureReview<Self::Closure>>>;
    fn close(
        &self,
        team: &Self::Team,
        review: &Self::Closure,
        lookup: bool,
    ) -> impl Future<Output = Result<ClosureResult, CloseError>>;
    fn create(
        &self,
        intent: &Intent,
    ) -> impl Future<Output = Result<Outcome<Self::Lookup>, CreateError>>;
    fn lookup(&self, pending: &Self::Lookup) -> impl Future<Output = Option<Creation>>;
}

type CountRenderer<'a> = dyn Fn(&str, [(&str, &str); 2]) -> Option<String> + 'a;

pub struct Copy<'a> {
    pub render_label: &'a dyn Fn(&str) -> Option<String>,
    pub render_count: &'a CountRenderer<'a>,
    pub language: &'a str,
    pub colors: u16,
    pub logo: &'a dyn Fn(usize, usize) -> Vec<String>,
    pub clip: fn(&str, u16) -> String,
    pub plain: fn(&str) -> String,
    pub wrap: fn(&str, u16) -> Vec<String>,
    pub member_label: fn(&str) -> String,
}

impl Copy<'_> {
    pub(super) fn label(&self, key: &str) -> String {
        (self.render_label)(key).unwrap_or_else(|| key.to_owned())
    }

    pub(super) fn count(&self, key: &str, number: usize, shown: usize) -> String {
        (self.render_count)(
            key,
            [("n", &number.to_string()), ("shown", &shown.to_string())],
        )
        .unwrap_or_default()
    }

    pub(super) fn language_label(&self) -> &'static str {
        super::language_label(self.language)
    }
}

#[cfg(test)]
mod tests {
    use super::{IntegrationState, Status, WorkerState};

    #[test]
    fn settings_actions_follow_reported_hook_and_skill_states() {
        assert!(matches!(
            IntegrationState::from_hook_status("configured"),
            IntegrationState::Current
        ));
        assert!(matches!(
            IntegrationState::from_hook_status("needs_update"),
            IntegrationState::NeedsUpdate
        ));
        assert!(matches!(
            IntegrationState::from_hook_status("not_configured"),
            IntegrationState::Missing
        ));
        assert!(matches!(
            IntegrationState::from_hook_status("unknown"),
            IntegrationState::Unavailable
        ));
        assert!(matches!(
            IntegrationState::from_skills([("current", true)].into_iter()),
            IntegrationState::Disabled
        ));
        assert!(matches!(
            IntegrationState::from_skills([("absent", false)].into_iter()),
            IntegrationState::Missing
        ));
        assert!(matches!(
            IntegrationState::from_skills([("current", false)].into_iter()),
            IntegrationState::Current
        ));
        assert!(matches!(
            IntegrationState::from_skills([("current", false), ("absent", false)].into_iter()),
            IntegrationState::NeedsUpdate
        ));
    }

    #[test]
    fn enrolled_team_shows_roles_without_unobserved_member_activity() {
        let status = Status::from_enrolled_team(
            "team".into(),
            "Examples".into(),
            [
                ("lead".into(), Some("coordinator".into()), true),
                ("reviewer".into(), None, false),
            ],
        );
        assert_eq!(status.seated_roles, 1);
        assert_eq!(status.vacant_role_ids, ["reviewer"]);
        assert!(!status.activity_visible);
        let members = status.members.unwrap();
        assert_eq!(members[0].member_id, "coordinator");
        assert!(members[0].is_coordinator);
        assert!(members[0].seat.is_none());
    }

    #[test]
    fn picker_owns_count_arguments_and_copy_fallbacks() {
        let copy = super::Copy {
            render_label: &|_| None,
            render_count: &|key, args| {
                (key == "count")
                    .then(|| format!("{}={} {}={}", args[0].0, args[0].1, args[1].0, args[1].1))
            },
            language: "ja",
            colors: 0,
            logo: &|_, _| Vec::new(),
            clip: |text, _| text.to_owned(),
            plain: str::to_owned,
            wrap: |text, _| vec![text.to_owned()],
            member_label: str::to_owned,
        };
        assert_eq!(copy.count("count", 8, 3), "n=8 shown=3");
        assert_eq!(copy.count("missing", 8, 3), "");
        assert_eq!(copy.label("missing"), "missing");
        assert_eq!(copy.language_label(), "herdr-picker-language-ja");
    }

    #[test]
    fn worker_settings_keep_starting_distinct_from_ready_and_unavailable() {
        for (installed, running, ready, expected) in [
            (false, false, None, "unconfigured"),
            (true, false, Some(true), "stopped"),
            (true, true, Some(false), "preparing"),
            (true, true, Some(true), "ready"),
            (true, true, None, "unavailable"),
        ] {
            let actual = match WorkerState::from_status(installed, running, ready) {
                WorkerState::Unconfigured => "unconfigured",
                WorkerState::Stopped => "stopped",
                WorkerState::Preparing => "preparing",
                WorkerState::Ready => "ready",
                WorkerState::Unavailable => "unavailable",
            };
            assert_eq!(actual, expected);
        }
    }
}
