//! Agent runtime definitions for use by the Worker and its adapters.

use std::ops::Range;

use serde::{Deserialize, de::DeserializeOwned};
use thiserror::Error;
use toml::Spanned;

const VERSION: i64 = 1;

/// Stable identifier for a family of agent runtimes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentRuntimeId(String);

impl AgentRuntimeId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Native delivery route advertised by a runtime definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeRoute {
    SessionSocket,
    SessionQueue,
}

/// Host-reported aliases associated with one runtime family.
#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostAliases {
    #[serde(default)]
    pub herdr: Vec<String>,
}

/// One decoded, versioned agent runtime definition.
#[derive(Debug, PartialEq, Eq)]
pub struct AgentDefinition {
    pub version: i64,
    pub id: AgentRuntimeId,
    pub display_name: String,
    pub native_routes: Vec<NativeRoute>,
    pub host_aliases: HostAliases,
}

/// A definition error with a byte range when the input identifies its location.
#[derive(Debug, Error)]
pub enum AgentDefinitionError {
    #[error("{message}")]
    Toml {
        message: String,
        span: Option<Range<usize>>,
    },

    #[error("unsupported AgentDefinition version {version}")]
    UnsupportedVersion { version: i64, span: Range<usize> },

    #[error("runtime ID must be lowercase ASCII kebab-case")]
    InvalidRuntimeId { span: Range<usize> },

    #[error("display name must not be blank")]
    BlankDisplayName { span: Range<usize> },
}

#[derive(Deserialize)]
struct VersionHeader {
    version: Spanned<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DefinitionV1 {
    version: i64,
    id: Spanned<String>,
    display_name: Spanned<String>,
    #[serde(default)]
    native_routes: Vec<NativeRoute>,
    #[serde(default)]
    host_aliases: HostAliases,
}

impl AgentDefinition {
    /// Read one TOML document, checking the format version before its fields.
    pub fn parse(source: &str) -> Result<Self, AgentDefinitionError> {
        let header: VersionHeader = decode(source)?;
        let version = *header.version.get_ref();
        if version != VERSION {
            return Err(AgentDefinitionError::UnsupportedVersion {
                version,
                span: header.version.span(),
            });
        }

        let definition: DefinitionV1 = decode(source)?;
        let valid_id = definition.id.get_ref().split('-').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
        if !valid_id {
            return Err(AgentDefinitionError::InvalidRuntimeId {
                span: definition.id.span(),
            });
        }
        if definition.display_name.get_ref().trim().is_empty() {
            return Err(AgentDefinitionError::BlankDisplayName {
                span: definition.display_name.span(),
            });
        }

        Ok(Self {
            version: definition.version,
            id: AgentRuntimeId(definition.id.into_inner()),
            display_name: definition.display_name.into_inner(),
            native_routes: definition.native_routes,
            host_aliases: definition.host_aliases,
        })
    }
}

/// Load the definitions embedded in the crate.
pub fn bundled_definitions() -> Result<[AgentDefinition; 2], AgentDefinitionError> {
    Ok([
        AgentDefinition::parse(include_str!("../definitions/claude-code.toml"))?,
        AgentDefinition::parse(include_str!("../definitions/codex.toml"))?,
    ])
}

fn decode<T: DeserializeOwned>(source: &str) -> Result<T, AgentDefinitionError> {
    toml::from_str(source).map_err(|error| AgentDefinitionError::Toml {
        span: error.span(),
        message: error.message().into(),
    })
}
