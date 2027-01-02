//! File selection and window choices for a draft.

use std::{
    fs,
    io::{self, Read as _},
    path::Path,
};

use super::{
    panes::{Binding, Pane},
    terminal::PaneState,
};

pub struct Draft<F> {
    pub path: String,
    pub source: String,
    pub name: String,
    pub formation: Option<F>,
    pub placements: Vec<(Binding, usize)>,
    pub coordinator: Option<Binding>,
    pub focus: usize,
}

impl<F: PartialEq> Draft<F> {
    /// Load a new source through the caller’s existing Formation parser.
    ///
    /// # Errors
    /// Returns file or parsing errors while retaining the existing draft.
    pub fn load_from(&mut self, parse: impl FnOnce(&str) -> io::Result<F>) -> io::Result<()> {
        let mut source = String::new();
        open_regular_file(Path::new(&self.path))?.read_to_string(&mut source)?;
        let formation = parse(&source)?;
        if self.formation.as_ref() != Some(&formation) {
            self.placements.clear();
        }
        self.formation = Some(formation);
        self.source = source;
        Ok(())
    }

    pub fn clear_file(&mut self) {
        self.path.clear();
        self.source.clear();
        self.formation = None;
        self.placements.clear();
    }

    pub fn choice(&self, pane: &Pane) -> Option<usize> {
        self.placements
            .iter()
            .find(|(target, _)| target.is_shown_by(pane))
            .map(|(_, role)| *role)
    }

    pub(super) fn select_coordinator(&mut self, binding: &Binding) {
        self.placements
            .retain(|(target, _)| !target.continues_as(binding));
        self.coordinator = Some(binding.clone());
    }

    pub fn cycle(&mut self, panes: &[Pane], count: usize) {
        let Some(pane) = panes.get(self.focus) else {
            return;
        };
        let current = self.choice(pane).map_or(0, |role| role + 1);
        let next = (current + 1) % (count + 1);
        self.placements
            .retain(|(target, _)| !target.is_shown_by(pane));
        if let Some(role) = next.checked_sub(1)
            && let Some(binding) = pane.vacancy()
        {
            self.placements.push((binding.clone(), role));
        }
    }

    pub fn reconcile(&mut self, panes: &[Pane]) -> bool {
        let before = self.placements.len();
        self.placements
            .retain_mut(|(target, _)| follow(target, panes));
        if let Some(coordinator) = &mut self.coordinator {
            follow(coordinator, panes);
        }
        self.focus = self.focus.min(panes.len().saturating_sub(1));
        before != self.placements.len()
    }
}

/// Carry newer evidence for the selected window, or report that the choice ended.
fn follow(target: &mut Binding, panes: &[Pane]) -> bool {
    let Some(pane) = panes.iter().find(|pane| target.is_shown_by(pane)) else {
        return false;
    };
    let Some(current) = pane.vacancy() else {
        // An incomplete read says nothing about the window until evidence returns.
        return !matches!(pane.state, PaneState::Seated | PaneState::NoAgent);
    };
    let continues = target.continues_as(current);
    if continues {
        target.clone_from(current);
    }
    continues
}

impl<F> Default for Draft<F> {
    fn default() -> Self {
        Self {
            path: String::new(),
            source: String::new(),
            name: String::new(),
            formation: None,
            placements: Vec::new(),
            coordinator: None,
            focus: 0,
        }
    }
}

fn open_regular_file(path: &Path) -> io::Result<fs::File> {
    use rustix::fs::{Mode, OFlags, open};

    let not_regular = || io::Error::new(io::ErrorKind::InvalidData, "Expected a regular file");
    if !fs::metadata(path)?.is_file() {
        return Err(not_regular());
    }
    // The path can change after metadata inspection. Never wait for a FIFO writer.
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
    let file = fs::File::from(open(path, flags, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(not_regular());
    }
    Ok(file)
}
