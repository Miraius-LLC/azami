//! Keyboard-driven Formation seating draft for an interactive client.

mod text;

pub use text::PickerText;

use std::collections::HashSet;

use thiserror::Error;

/// Supplies the picker view and accepts a confirmed draft.
pub trait PickerClient {
    type Error: std::error::Error;

    fn read(&mut self) -> Result<View, Self::Error>;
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
    pub id: String,
    pub label: String,
    pub role: Option<usize>,
}

#[derive(Clone)]
pub struct View {
    pub run: Run,
    pub roles: Vec<String>,
    pub panes: Vec<Pane>,
}

/// The confirmed choices for the entire draft.
pub struct Plan {
    pub run: Run,
    pub seats: Vec<Seat>,
}

pub struct Seat {
    pub pane_id: String,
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
pub enum OpenError<E> {
    #[error("could not read the seating view")]
    Read(#[source] E),
    #[error("the seating view refers to a Role outside the Formation definition")]
    InvalidRole,
}

pub struct Row<'a> {
    pub label: &'a str,
    pub role: Option<&'a str>,
    pub focused: bool,
}

pub struct Picker<'a, C> {
    client: &'a mut C,
    view: View,
    selected: Vec<Option<usize>>,
    focus: usize,
    closed: Option<Outcome>,
}

impl<'a, C: PickerClient> Picker<'a, C> {
    pub fn open(client: &'a mut C) -> Result<Self, OpenError<C::Error>> {
        let view = client.read().map_err(OpenError::Read)?;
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
                role: role.map(|role| self.view.roles[role].as_str()),
                focused: index == self.focus,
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
                pane_id: pane.id.clone(),
                role: role.map(|role| self.view.roles[role].clone()),
            })
            .collect();
        // A failed call may have reached the server. Repeated input never resends it.
        self.closed = Some(Outcome::SubmissionFailed);
        self.client.apply(Plan {
            run: self.view.run.clone(),
            seats,
        })?;
        self.closed = Some(Outcome::Applied);
        Ok(Outcome::Applied)
    }
}
