use std::{error::Error, fmt};

use crate::{Origin, WorkflowValues};

/// The full verification entry point selected for the repository.
#[derive(Debug, Eq, PartialEq)]
pub struct FullSuite<'a> {
    pub entry_point: &'a str,
    pub origin: FullSuiteOrigin<'a>,
}

/// Whether the full suite came from shared settings or the repository's registry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FullSuiteOrigin<'a> {
    Configured(Origin<'a>),
    RepositoryRegistration,
}

/// Verification cannot proceed when the required full suite is unavailable.
#[derive(Debug, Eq, PartialEq)]
pub enum FullSuiteError<'a> {
    BlankConfigured(Origin<'a>),
    Missing,
}

impl fmt::Display for FullSuiteError<'_> {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::BlankConfigured(_) => {
                "Set shipping.checks.full_suite to a full-suite entry point or remove the blank setting."
            }
            Self::Missing => {
                "Set shipping.checks.full_suite or register the repository's full check suite before verification."
            }
        })
    }
}

impl Error for FullSuiteError<'_> {}

impl WorkflowValues<'_> {
    /// Select the full suite when no check selection applies or a changed path
    /// is unclassified. The registered entry point must belong to the same
    /// repository. An explicit setting takes precedence, and an error blocks
    /// the caller from proceeding with verification.
    pub fn required_full_suite<'a>(
        &'a self,
        registered_entry_point: Option<&'a str>,
    ) -> Result<FullSuite<'a>, FullSuiteError<'a>> {
        if let Some(configured) = &self.full_suite {
            if configured.value.trim().is_empty() {
                return Err(FullSuiteError::BlankConfigured(configured.origin));
            }
            return Ok(FullSuite {
                entry_point: &configured.value,
                origin: FullSuiteOrigin::Configured(configured.origin),
            });
        }

        let entry_point = registered_entry_point
            .filter(|entry_point| !entry_point.trim().is_empty())
            .ok_or(FullSuiteError::Missing)?;
        Ok(FullSuite {
            entry_point,
            origin: FullSuiteOrigin::RepositoryRegistration,
        })
    }
}
