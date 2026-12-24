//! Keyboard routing and local editing for the Picker.

use crossterm::event::KeyCode;

use super::terminal::Tab;

#[derive(Clone, Copy)]
pub enum Edit {
    File,
    Name,
    NewRole,
}

pub struct Editing {
    pub field: Edit,
    pub value: String,
}

pub enum Panel {
    Windows,
    Close { refreshable: bool },
    Created,
    Added,
    AddReview,
    CreateReview,
}

pub struct Controls {
    pub tab: Tab,
    pub panel: Panel,
    pub loading: bool,
    pub seated: bool,
    pub multiple_seats: bool,
    pub dismissible: bool,
}

pub enum Action {
    None,
    Quit,
    Switch(Tab),
    Dismiss,
    Edit(Edit),
    Apply(Editing),
    CloseReview,
    ConfirmClose,
    LookupCreate,
    RefreshAddition,
    ConfirmAddition,
    ConfirmCreate,
    Scroll(bool),
    RefreshPanes,
    SwitchPlace,
    MovePane(bool),
    NextSeat,
    SelectRole,
    CycleRole(bool),
    ReviewCreate,
    ReviewAddition,
    MoveTeam(bool),
    ReadTeam,
    ReadTeams(bool),
}

impl Controls {
    pub fn action(self, key: KeyCode, editing: &mut Option<Editing>) -> Action {
        use Action::*;

        if let Some(edit) = editing {
            match key {
                KeyCode::Esc => *editing = Option::None,
                KeyCode::Enter => return editing.take().map_or(None, Apply),
                KeyCode::Backspace => {
                    edit.value.pop();
                }
                KeyCode::Char(character) if !character.is_control() && edit.value.len() < 4096 => {
                    edit.value.push(character);
                }
                _ => {}
            }
            return None;
        }
        if matches!(
            key,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Left | KeyCode::Right
        ) {
            return Switch(
                self.tab
                    .switch(matches!(key, KeyCode::BackTab | KeyCode::Left)),
            );
        }
        if matches!(key, KeyCode::Esc | KeyCode::Char('q' | 'Q')) {
            return if self.tab == Tab::Picker && self.dismissible {
                Dismiss
            } else {
                Quit
            };
        }
        let refresh = matches!(key, KeyCode::Char('r' | 'R'));
        let confirm = matches!(key, KeyCode::Char('c' | 'C'));
        let scroll = || match key {
            KeyCode::PageDown | KeyCode::Down => Scroll(true),
            KeyCode::PageUp | KeyCode::Up => Scroll(false),
            _ => None,
        };
        match (self.tab, self.panel) {
            (Tab::Picker, Panel::Close { refreshable }) => {
                if confirm {
                    ConfirmClose
                } else if refresh && refreshable {
                    CloseReview
                } else {
                    scroll()
                }
            }
            (Tab::Picker, Panel::Created) if refresh || key == KeyCode::Enter => LookupCreate,
            (Tab::Picker, Panel::Added) if refresh => RefreshAddition,
            (Tab::Picker, Panel::CreateReview) => {
                if confirm {
                    ConfirmCreate
                } else {
                    scroll()
                }
            }
            (Tab::Picker, Panel::AddReview) => {
                if confirm {
                    ConfirmAddition
                } else {
                    scroll()
                }
            }
            (Tab::Picker, Panel::Windows) => match key {
                KeyCode::Char('d' | 'D') if !self.loading => CloseReview,
                KeyCode::Char('f' | 'F') if !self.seated => Edit(self::Edit::File),
                KeyCode::Char('n' | 'N') if !self.seated => Edit(self::Edit::Name),
                KeyCode::Char('r' | 'R') => RefreshPanes,
                KeyCode::Char('l' | 'L') => SwitchPlace,
                KeyCode::Up | KeyCode::Down => MovePane(key == KeyCode::Down),
                KeyCode::Char('t' | 'T') if self.multiple_seats && !self.loading => NextSeat,
                KeyCode::Char(' ') if !self.loading => SelectRole,
                KeyCode::Char('n' | 'N') if !self.loading => Edit(self::Edit::NewRole),
                KeyCode::Char('e' | 'E') if !self.loading => CycleRole(key == KeyCode::Char('e')),
                KeyCode::Enter if !self.loading && !self.seated => ReviewCreate,
                KeyCode::Enter if !self.loading => ReviewAddition,
                _ => None,
            },
            (Tab::Teams, _) => match key {
                KeyCode::Up | KeyCode::Down => MoveTeam(key == KeyCode::Down),
                KeyCode::Enter => ReadTeam,
                KeyCode::Char('r' | 'R') => ReadTeams(false),
                KeyCode::Char('m' | 'M') => ReadTeams(true),
                _ => None,
            },
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Place {
    #[default]
    Nearby,
    Elsewhere,
    Remote,
}

impl Place {
    pub fn next(self) -> Self {
        match self {
            Self::Nearby => Self::Elsewhere,
            Self::Elsewhere => Self::Remote,
            Self::Remote => Self::Nearby,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Nearby => "herdr-picker-place-nearby",
            Self::Elsewhere => "herdr-picker-place-elsewhere",
            Self::Remote => "herdr-picker-place-remote",
        }
    }
}
