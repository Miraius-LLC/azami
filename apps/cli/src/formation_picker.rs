//! Keyboard-driven Formation seating draft for an interactive client.

mod server;
mod text;

pub(crate) use server::{TargetSelectionError, target_by_label};
pub use text::PickerText;

use std::collections::HashSet;

use azami_client::{ObservationFreshness, SeatingIssue, SeatingIssueReason, SeatingRecoveryAction};
use thiserror::Error;

/// Accepts a confirmed draft at the Run command boundary.
pub trait PickerClient {
    type Error: std::error::Error;

    fn apply(&mut self, plan: Plan) -> Result<(), Self::Error>;
}

/// The Run to start or edit.
#[derive(Clone)]
pub enum Run {
    New {
        formation: String,
    },
    Active {
        id: String,
        formation: String,
        started_at: String,
    },
}

/// One pane in the view. The current Role is an index into the view's ordered Roles.
#[derive(Clone)]
pub struct Pane {
    pub target: PaneTarget,
    pub label: String,
    pub freshness: ObservationFreshness,
    pub agent_runtime_id: Option<String>,
    pub activity: Option<String>,
    pub role: Option<usize>,
    pub seating_issue: Option<SeatingIssue>,
}

/// Pane identity and the precondition supplied by the server for its binding.
#[derive(Clone)]
pub struct PaneTarget {
    pub node_id: String,
    pub pane_id: String,
    pub session_id: Option<String>,
    pub binding_revision: Option<String>,
}

#[derive(Clone)]
pub struct View {
    pub run: Run,
    pub roles: Vec<String>,
    pub panes: Vec<Pane>,
    pub seating_plan_revision: Option<String>,
}

/// The confirmed choices for the entire draft.
pub struct Plan {
    pub run: Run,
    pub seats: Vec<Seat>,
    pub seating_plan_revision: Option<String>,
}

pub struct Seat {
    pub target: PaneTarget,
    pub role: Option<String>,
}

pub enum Input {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Esc,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Editing,
    Conflict,
    Applied,
    Discarded,
    SubmissionFailed,
}

#[derive(Debug, Error)]
pub enum OpenError {
    #[error("could not read the seating view")]
    Read(#[source] azami_client::ClientError),
    #[error("the seating view refers to a Role outside the Formation definition")]
    InvalidRole,
}

pub struct Row<'a> {
    pub label: &'a str,
    pub freshness: ObservationFreshness,
    pub agent_runtime_id: Option<&'a str>,
    pub activity: Option<&'a str>,
    pub role: Option<&'a str>,
    pub focused: bool,
    pub seating_issue: Option<&'a SeatingIssue>,
}

fn identity_pending(issue: &SeatingIssue) -> bool {
    issue.reason.as_known() == Some(SeatingIssueReason::IdentityPending)
        && issue.recovery_action.as_known() == Some(SeatingRecoveryAction::InteractWithAgent)
}

pub struct Picker<'a, C> {
    client: &'a mut C,
    view: View,
    selected: Vec<Option<usize>>,
    focus: usize,
    closed: Option<Outcome>,
}

impl<'a, C: PickerClient> Picker<'a, C> {
    pub fn open(client: &'a mut C, view: View) -> Result<Self, OpenError> {
        let selected: Vec<_> = view.panes.iter().map(|pane| pane.role).collect();
        if selected
            .iter()
            .flatten()
            .any(|role| *role >= view.roles.len())
        {
            return Err(OpenError::InvalidRole);
        }
        Ok(Self {
            client,
            view,
            selected,
            focus: 0,
            closed: None,
        })
    }

    pub fn input(&mut self, input: Input) -> Result<Outcome, C::Error> {
        if let Some(outcome) = self.closed {
            return Ok(outcome);
        }
        match input {
            Input::Up => self.focus = self.focus.saturating_sub(1),
            Input::Down => self.focus = (self.focus + 1).min(self.selected.len().saturating_sub(1)),
            Input::Left => self.cycle(false),
            Input::Right => self.cycle(true),
            Input::Enter => return self.confirm(),
            Input::Esc => {
                self.selected = self.view.panes.iter().map(|pane| pane.role).collect();
                self.closed = Some(Outcome::Discarded);
                return Ok(Outcome::Discarded);
            }
        }
        Ok(Outcome::Editing)
    }

    pub fn rows(&self) -> Vec<Row<'_>> {
        self.view
            .panes
            .iter()
            .zip(&self.selected)
            .enumerate()
            .map(|(index, (pane, role))| Row {
                label: &pane.label,
                freshness: pane.freshness,
                agent_runtime_id: pane.agent_runtime_id.as_deref(),
                activity: pane.activity.as_deref(),
                role: role.map(|role| self.view.roles[role].as_str()),
                focused: index == self.focus,
                seating_issue: pane.seating_issue.as_ref(),
            })
            .collect()
    }

    fn cycle(&mut self, forward: bool) {
        let Some(selection) = self.selected.get_mut(self.focus) else {
            return;
        };
        let choice = selection.map_or(0, |role| role + 1);
        let last = self.view.roles.len();
        let next = if forward {
            (choice + 1) % (last + 1)
        } else if choice == 0 {
            last
        } else {
            choice - 1
        };
        *selection = next.checked_sub(1);
    }

    fn confirm(&mut self) -> Result<Outcome, C::Error> {
        let mut occupied = HashSet::new();
        if self
            .selected
            .iter()
            .flatten()
            .any(|role| !occupied.insert(role))
        {
            return Ok(Outcome::Conflict);
        }
        let seats = self
            .view
            .panes
            .iter()
            .zip(&self.selected)
            .map(|(pane, role)| Seat {
                target: pane.target.clone(),
                role: role.map(|role| self.view.roles[role].clone()),
            })
            .collect();
        // A failed call may have reached the server. Repeated input never resends it.
        self.closed = Some(Outcome::SubmissionFailed);
        self.client.apply(Plan {
            run: self.view.run.clone(),
            seats,
            seating_plan_revision: self.view.seating_plan_revision.clone(),
        })?;
        self.closed = Some(Outcome::Applied);
        Ok(Outcome::Applied)
    }
}
