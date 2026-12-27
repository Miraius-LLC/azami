//! File selection and window choices for a draft.

use std::{
    collections::HashSet,
    fs,
    io::{self, Read as _},
    path::Path,
};

use super::panes::{Binding, Pane};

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

    pub fn choice(&self, binding: &Binding) -> Option<usize> {
        self.placements
            .iter()
            .find(|(target, _)| target.matches_selection(binding))
            .map(|(_, role)| *role)
    }

    pub(super) fn select_coordinator(&mut self, binding: &Binding) {
        self.placements
            .retain(|(target, _)| !target.matches_selection(binding));
        self.coordinator = Some(binding.clone());
    }

    pub fn cycle(&mut self, panes: &[Pane], count: usize) {
        let Some(binding) = panes.get(self.focus).and_then(Pane::vacancy) else {
            return;
        };
        let current = self.choice(binding).map_or(0, |role| role + 1);
        let next = (current + 1) % (count + 1);
        self.placements
            .retain(|(target, _)| !target.matches_selection(binding));
        if let Some(role) = next.checked_sub(1) {
            self.placements.push((binding.clone(), role));
        }
    }

    pub fn reconcile(&mut self, panes: &[Pane]) -> bool {
        let available: HashSet<_> = panes.iter().filter_map(Pane::vacancy).collect();
        let before = self.placements.len();
        self.placements.retain(|(target, _)| {
            available
                .iter()
                .any(|current| target.matches_selection(current))
        });
        self.focus = self.focus.min(panes.len().saturating_sub(1));
        before != self.placements.len()
    }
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
