//! Shared Formation use cases for authenticated server entry points.

use std::sync::Arc;

use azami_formation::{ReplayError, Run, RunId};
use azami_storage::{LedgerError, Storage};
use thiserror::Error;

/// Failure to reconstruct the committed state of a Run.
#[derive(Debug, Error)]
pub enum LoadRunError {
    #[error(transparent)]
    Ledger(#[from] LedgerError),
    #[error("Could not replay the Run history: {0}")]
    InvalidHistory(#[from] ReplayError),
}

/// Run lifecycle operations backed by the deployment's ledger.
pub struct RunLifecycle {
    storage: Arc<Storage>,
}

impl RunLifecycle {
    #[must_use]
    pub fn new(storage: Arc<Storage>) -> Self {
        Self { storage }
    }

    /// Reconstructs a Run from its committed Events.
    ///
    /// The server must authorize access before calling this operation.
    /// An absent history returns `None`.
    ///
    /// # Errors
    ///
    /// Returns an error if the ledger cannot be read or its history cannot
    /// be replayed.
    pub async fn load_run(&self, run: &RunId) -> Result<Option<Run>, LoadRunError> {
        let events: Vec<_> = self
            .storage
            .read_run_events(run)
            .await?
            .into_iter()
            .map(|stored| stored.entry.event)
            .collect();
        if events.is_empty() {
            return Ok(None);
        }
        Ok(Some(Run::replay(&events)?))
    }
}
