//! Keyboard routing and local editing for the Picker.

use crossterm::event::KeyCode;

use super::terminal::Tab;

#[derive(Clone, Copy)]
pub enum Edit {
    File,
    Name,
}

pub struct Editing {
    pub field: Edit,
    pub value: String,
}

pub enum Panel {
    Windows,
    Close { refreshable: bool },
    CloseLookup,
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
    pub button: Option<Button>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Button {
    #[default]
    Confirm,
    Disband,
    Close,
}

impl Button {
    pub const ALL: [Self; 3] = [Self::Confirm, Self::Disband, Self::Close];

    pub fn step(self, back: bool) -> Self {
        Self::ALL[(self as usize + if back { 2 } else { 1 }) % Self::ALL.len()]
    }
}

pub enum Action {
    None,
    Quit,
    Switch(Tab),
    FocusActions,
    MoveAction(bool),
    Dismiss,
    Edit(Edit),
    Apply(Editing),
    CloseReview,
    ConfirmClose,
    LookupCreate,
    RefreshAddition,
    ResetSeats,
    ConfirmAddition,
    ConfirmCreate,
    Scroll(bool),
    RefreshPanes,
    SwitchPlace,
    MovePane(bool),
    NextSeat,
    SelectRole,
    SelectCoordinator,
    ReviewCreate,
    ReviewAddition,
    ShowLoadingHint,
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
        if self.tab == Tab::Picker && matches!(self.panel, Panel::Windows) {
            match key {
                KeyCode::Tab | KeyCode::BackTab => return FocusActions,
                KeyCode::Left | KeyCode::Right if self.button.is_some() => {
                    return MoveAction(key == KeyCode::Left);
                }
                KeyCode::Char(' ') | KeyCode::Up | KeyCode::Down if self.button.is_some() => {
                    return None;
                }
                KeyCode::Enter => {
                    return match self.button {
                        Some(Button::Close) => Quit,
                        _ if self.loading => ShowLoadingHint,
                        Some(Button::Confirm) if self.seated => ReviewAddition,
                        Some(Button::Confirm) => ReviewCreate,
                        Some(Button::Disband) => CloseReview,
                        _ => None,
                    };
                }
                _ => {}
            }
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
            (Tab::Picker, Panel::CloseLookup) if key == KeyCode::Enter => ConfirmClose,
            (Tab::Picker, Panel::Close { refreshable }) => {
                if confirm || key == KeyCode::Enter {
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
                if refresh {
                    RefreshPanes
                } else if key == KeyCode::Enter {
                    ConfirmCreate
                } else {
                    scroll()
                }
            }
            (Tab::Picker, Panel::AddReview) => {
                if refresh {
                    ResetSeats
                } else if key == KeyCode::Enter {
                    ConfirmAddition
                } else {
                    scroll()
                }
            }
            (Tab::Picker, Panel::Windows) => match key {
                KeyCode::Char('f' | 'F') if !self.seated => Edit(self::Edit::File),
                KeyCode::Char('n' | 'N') if !self.seated => Edit(self::Edit::Name),
                KeyCode::Char('r' | 'R') => RefreshPanes,
                KeyCode::Char('l' | 'L') => SwitchPlace,
                KeyCode::Up | KeyCode::Down => MovePane(key == KeyCode::Down),
                KeyCode::Char('t' | 'T') if self.multiple_seats && !self.loading => NextSeat,
                KeyCode::Char('c' | 'C') if !self.seated => SelectCoordinator,
                KeyCode::Char(' ') => SelectRole,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_during_initial_read_explains_why_the_window_list_must_wait() {
        let action = |button| {
            Controls {
                tab: Tab::Picker,
                panel: Panel::Windows,
                loading: true,
                seated: false,
                multiple_seats: false,
                dismissible: false,
                button,
            }
            .action(KeyCode::Enter, &mut None)
        };
        assert!(matches!(action(None), Action::ShowLoadingHint));
        assert!(matches!(action(Some(Button::Close)), Action::Quit));
    }

    fn enter(button: Button, seated: bool, loading: bool) -> Action {
        Controls {
            tab: Tab::Picker,
            panel: Panel::Windows,
            loading,
            seated,
            multiple_seats: false,
            dismissible: false,
            button: Some(button),
        }
        .action(KeyCode::Enter, &mut None)
    }

    #[test]
    fn enter_during_initial_read_explains_why_creation_must_wait() {
        assert!(matches!(
            enter(Button::Confirm, false, true),
            Action::ShowLoadingHint
        ));
        assert!(matches!(
            enter(Button::Confirm, false, false),
            Action::ReviewCreate
        ));
    }

    #[test]
    fn enter_during_initial_read_explains_why_addition_must_wait() {
        assert!(matches!(
            enter(Button::Confirm, true, true),
            Action::ShowLoadingHint
        ));
        assert!(matches!(
            enter(Button::Confirm, true, false),
            Action::ReviewAddition
        ));
    }

    #[test]
    fn enter_during_initial_read_explains_why_disbanding_must_wait() {
        assert!(matches!(
            enter(Button::Disband, true, true),
            Action::ShowLoadingHint
        ));
        assert!(matches!(
            enter(Button::Disband, true, false),
            Action::CloseReview
        ));
    }
}
