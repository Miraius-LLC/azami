use std::collections::HashSet;

use thiserror::Error;

use crate::{AgentDefinition, AgentDefinitionError, bundled_definitions};

/// Validated runtime definitions with unambiguous Herdr aliases.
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

    #[error("runtime {id:?} has a blank Herdr alias")]
    BlankHerdrAlias { id: String },

    #[error("duplicate Herdr alias {alias:?}")]
    DuplicateHerdrAlias { alias: String },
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

    /// Resolve either a runtime ID or a label supplied by an adapter.
    pub fn resolve(&self, label: &str) -> Option<&AgentDefinition> {
        self.definitions
            .iter()
            .find(|definition| definition.id.as_str() == label)
            .or_else(|| self.resolve_herdr_alias(label))
    }

    /// Find the runtime for an exact Herdr alias. The caller verifies the live session.
    pub fn resolve_herdr_alias(&self, alias: &str) -> Option<&AgentDefinition> {
        self.definitions.iter().find(|definition| {
            definition
                .host_aliases
                .herdr
                .iter()
                .any(|name| name == alias)
        })
    }

    fn validate(definitions: Vec<AgentDefinition>) -> Result<Self, AgentCatalogError> {
        let mut ids = HashSet::new();
        let mut aliases = HashSet::new();

        for definition in &definitions {
            let id = definition.id.as_str();
            if !ids.insert(id) {
                return Err(AgentCatalogError::DuplicateId { id: id.into() });
            }
            for alias in &definition.host_aliases.herdr {
                if alias.trim().is_empty() {
                    return Err(AgentCatalogError::BlankHerdrAlias { id: id.into() });
                }
                if !aliases.insert(alias.as_str()) {
                    return Err(AgentCatalogError::DuplicateHerdrAlias {
                        alias: alias.clone(),
                    });
                }
            }
        }

        Ok(Self { definitions })
    }
}
