//! Fixed foreground Worker notices and their presentation-only stability policy.

use std::{io::Write, time::Duration};

use crate::{Language, catalog::cached_product_catalog};

/// Presentation input; a connection must already be locally initialized.
#[derive(Clone, Copy, Debug)]
pub enum WorkerDisplayEvent {
    Waiting,
    Connected,
    Disconnected,
    Stopping,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Initial,
    InitialWaiting,
    Running,
    Interrupted(Option<Duration>),
    Ended,
}

/// One fixed catalog message, optionally followed by first-notice guidance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerNotice {
    key: &'static str,
    guidance: bool,
}

/// A bounded state machine, driven by monotonic elapsed time from its caller.
/// It never changes transport timing and retains only the latest recovery deadline.
pub struct WorkerDisplay {
    state: State,
    guided: bool,
}

impl Default for WorkerDisplay {
    fn default() -> Self {
        Self {
            state: State::Initial,
            guided: false,
        }
    }
}

impl WorkerDisplay {
    pub fn observe(&mut self, event: WorkerDisplayEvent, now: Duration) -> Option<WorkerNotice> {
        use WorkerDisplayEvent::*;
        if self.state == State::Ended {
            return None;
        }
        let key = match event {
            Failed => {
                self.state = State::Ended;
                return None;
            }
            Stopping => {
                self.state = State::Ended;
                "cli-worker-stopping"
            }
            Waiting if self.state == State::Initial => {
                self.state = State::InitialWaiting;
                "cli-worker-waiting"
            }
            Connected if matches!(self.state, State::Initial | State::InitialWaiting) => {
                self.state = State::Running;
                "cli-worker-connected"
            }
            Connected if matches!(self.state, State::Interrupted(_)) => {
                self.state = State::Interrupted(Some(now + Duration::from_secs(2)));
                return None;
            }
            Disconnected if self.state == State::Running => {
                self.state = State::Interrupted(None);
                "cli-worker-interrupted"
            }
            Disconnected if matches!(self.state, State::Interrupted(_)) => {
                self.state = State::Interrupted(None);
                return None;
            }
            _ => return None,
        };
        let guidance = !self.guided && matches!(event, Waiting | Connected);
        self.guided |= guidance;
        Some(WorkerNotice { key, guidance })
    }

    pub fn deadline(&self) -> Option<Duration> {
        match self.state {
            State::Interrupted(deadline) => deadline,
            _ => None,
        }
    }

    /// Check the latest state again after transport/shutdown have been polled.
    pub fn expire(&mut self, now: Duration) -> Option<WorkerNotice> {
        if self.deadline().is_some_and(|deadline| deadline <= now) {
            self.state = State::Running;
            Some(WorkerNotice {
                key: "cli-worker-restored",
                guidance: false,
            })
        } else {
            None
        }
    }
}

/// Both output streams must be terminals; stdin is deliberately irrelevant.
pub fn worker_notices_enabled(json: bool, stdout_terminal: bool, stderr_terminal: bool) -> bool {
    !json && stdout_terminal && stderr_terminal
}

/// Optional notices cannot change a Worker's operational result on write failure.
/// Render into the caller's buffer; the executable owns cancellable terminal output.
pub fn write_worker_notice(mut output: impl Write, language: Language, notice: WorkerNotice) {
    let Some(catalog) = cached_product_catalog(language) else {
        return;
    };
    let Ok(mut text) = catalog.render(notice.key, &[]) else {
        return;
    };
    if notice.guidance {
        let Ok(guidance) = catalog.render("cli-worker-keep-open", &[]) else {
            return;
        };
        text.push_str(&guidance);
    }
    text.push('\n');
    let _ = output.write_all(text.as_bytes());
}
