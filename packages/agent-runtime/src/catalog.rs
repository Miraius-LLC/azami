use std::collections::HashSet;

use thiserror::Error;

use crate::{AgentDefinition, AgentDefinitionError, bundled_definitions};

/// Validated runtime definitions keyed by their canonical IDs.
#[derive(Debug)]
pub struct AgentCatalog {
    definitions: Vec<AgentDefinition>,
}

/// A definition failed to load or conflicted with a catalog entry.
#[derive(Debug, Error)]
pub enum AgentCatalogError {
    #[error(transparent)]
    Definition(#[from] AgentDefinitionError),

    #[error("duplicate runtime ID {id:?}")]
    DuplicateId { id: String },
}

impl AgentCatalog {
    /// Load and validate the embedded runtime definitions.
    pub fn bundled() -> Result<Self, AgentCatalogError> {
        Self::validate(bundled_definitions()?.into())
    }

    /// Load and validate a catalog from TOML documents.
    pub fn parse<'a>(
        sources: impl IntoIterator<Item = &'a str>,
    ) -> Result<Self, AgentCatalogError> {
        let definitions = sources
            .into_iter()
            .map(AgentDefinition::parse)
            .collect::<Result<Vec<_>, _>>()?;
        Self::validate(definitions)
    }

    /// Find a runtime by its exact ID.
    pub fn resolve(&self, id: &str) -> Option<&AgentDefinition> {
        self.definitions
            .iter()
            .find(|definition| definition.id.as_str() == id)
    }

    fn validate(definitions: Vec<AgentDefinition>) -> Result<Self, AgentCatalogError> {
        let mut ids = HashSet::new();

        for definition in &definitions {
            let id = definition.id.as_str();
            if !ids.insert(id) {
                return Err(AgentCatalogError::DuplicateId { id: id.into() });
            }
        }

        Ok(Self { definitions })
    }
}
