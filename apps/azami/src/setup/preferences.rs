//! Editable setup values stay in memory until the setup plan is confirmed.

use std::path::PathBuf;

use azami_cli::{Failure, Language};

pub(super) enum Preference {
    Language {
        initial: Language,
        selected: Language,
    },
}

pub(super) fn editable(language: Language, language_explicit: bool) -> Vec<Preference> {
    let mut preferences = Vec::new();
    if !language_explicit {
        preferences.push(Preference::Language {
            initial: language,
            selected: language,
        });
    }
    preferences
}

pub(super) fn display_language(preferences: &[Preference], default: Language) -> Language {
    preferences
        .iter()
        .fold(default, |_, preference| match preference {
            Preference::Language { selected, .. } => *selected,
        })
}

impl Preference {
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Language { .. } => "language",
        }
    }

    pub(super) fn value(&self) -> &'static str {
        match self {
            Self::Language {
                selected: Language::Japanese,
                ..
            } => "日本語",
            Self::Language {
                selected: Language::English,
                ..
            } => "English",
        }
    }

    pub(super) fn switch(&mut self) {
        match self {
            Self::Language { selected, .. } => {
                *selected = match selected {
                    Language::Japanese => Language::English,
                    Language::English => Language::Japanese,
                };
            }
        }
    }

    pub(super) fn changed(&self) -> bool {
        match self {
            Self::Language { initial, selected } => initial != selected,
        }
    }

    pub(super) fn save_if_changed(&self) -> Result<(), Failure> {
        if !self.changed() {
            return Ok(());
        }
        match self {
            Self::Language { selected, .. } => {
                let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
                let home = std::env::var_os("HOME").map(PathBuf::from);
                azami_config::save_user_language(xdg.as_deref(), home.as_deref(), selected.tag())
                    .map_err(|source| Failure::SetupLanguageSave {
                        path: azami_config::user_config_path(xdg.as_deref(), home.as_deref()),
                        source,
                    })
            }
        }
    }
}
