//! Scoped operations and display data for the bundled seating picker.

use std::{future::Future, pin::Pin};

/// Picker operations run in the foreground UI task, on the caller's thread.
pub type PickerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Target {
    pub node: String,
    pub pane: String,
    pub revision: String,
}

#[derive(Clone, Copy)]
pub enum PaneState {
    Ready,
    Pending,
    Stale,
    Unavailable,
}

pub struct Pane {
    pub node: String,
    pub id: String,
    pub label: String,
    pub state: PaneState,
    pub binding: Option<Target>,
    pub source: bool,
}

pub struct PaneView {
    pub enrolled: bool,
    pub panes: Result<Vec<Pane>, PickerError>,
}

#[derive(Clone, Default)]
pub struct Settings {
    pub endpoint: Option<String>,
    pub endpoint_source: Option<String>,
    pub language_source: Option<String>,
}

pub struct Context {
    pub settings: Option<Settings>,
    pub teams_error: Option<PickerError>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Formation {
    pub roles: Vec<String>,
    pub coordinator: String,
}

pub struct Placement {
    pub role: String,
    pub binding: Target,
}

pub struct Review {
    pub name: String,
    pub seats: Vec<Placement>,
}

pub struct Team {
    pub id: String,
    pub name: Option<String>,
}

pub struct TeamPage {
    pub teams: Vec<Team>,
    pub next: String,
}

pub struct Member {
    pub role: String,
    pub id: String,
    pub activity: Activity,
}

pub enum Activity {
    Stale,
    Available(Option<String>),
    Unavailable,
}

pub struct TeamDetail {
    pub team: Team,
    pub members: Vec<Member>,
    pub vacant_roles: Vec<String>,
}

pub enum Outcome {
    Created(Team),
    Unknown { team_id: String },
}

/// A failed picker operation, independent of the presentation adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerError {
    SourceUnavailable,
    ReadFailed,
    MissingDraft,
    InvalidTeamName,
    DraftTargetChanged,
    ConflictingSeats,
    CoordinatorUnassigned,
    CoordinatorNotSource,
    MissingServerOrigin,
    MissingOperatorCredential,
    UnreadableOperatorCredential,
    OperatorConnectionFailed,
    InvalidSettings,
    ProtocolIncompatible,
    ReadDenied,
    TeamNameConflict,
    SeatingChanged,
    CreateDenied,
    CreateConnectionFailed,
    LedgerContainsSecret,
    CreateRefused,
    PendingCreate,
}

/// The host owns credentials, the reviewed draft, and any pending Command ID.
pub trait Host {
    fn context(&self) -> Context;
    fn panes(&mut self, source: String) -> PickerFuture<'_, PaneView>;
    fn teams(&mut self, page: String) -> PickerFuture<'_, Result<TeamPage, PickerError>>;
    fn team(&self, id: String) -> PickerFuture<'_, Result<TeamDetail, PickerError>>;
    fn formation(&self, source: &str, previous: &str) -> Option<(Formation, bool)>;
    fn preview(
        &mut self,
        name: &str,
        formation: &str,
        seats: &[(Target, usize)],
    ) -> Result<Review, PickerError>;
    fn apply(&mut self) -> PickerFuture<'_, Result<Outcome, PickerError>>;
    fn lookup(&mut self) -> PickerFuture<'_, Option<Team>>;
}
