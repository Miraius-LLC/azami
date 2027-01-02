//! Agent runtime definitions for use by the Worker and its adapters.

use std::{collections::HashSet, ops::Range};

use serde::{Deserialize, de::DeserializeOwned};
use thiserror::Error;
use toml::Spanned;

pub mod agy;
mod catalog;

pub use catalog::{AgentCatalog, AgentCatalogError};

/// Default TUI override for an Azami-managed Codex launch.
pub const CODEX_TUI_CONFIG_OVERRIDE: &str = "notice.hide_rate_limit_model_nudge=true";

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeRoute {
    SessionSocket,
    SessionQueue,
}

/// How much input a conversation can hold before its runtime drops more.
///
/// Tasks and their cancellations use the urgent limits, so waiting Messages
/// cannot keep them from the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiverQueue {
    pub unread: usize,
    pub urgent_unread: usize,
    /// Inputs accepted at once after a quiet period.
    pub burst: u32,
    pub urgent_burst: u32,
    /// Time to regain room for one input after a burst.
    pub refill_ms: u32,
}

/// One decoded, versioned agent runtime definition.
#[derive(Debug, PartialEq, Eq)]
pub struct AgentDefinition {
    pub version: i64,
    pub id: AgentRuntimeId,
    pub display_name: String,
    pub invocation_env: Option<String>,
    /// Names the root conversation when `invocation_env` can name a child agent's.
    pub session_env: Option<String>,
    /// The runtime attaches an ordinary receiver to a local conversation server.
    pub shared_server_conversations: bool,
    pub native_routes: Vec<NativeRoute>,
    pub receiver_queue: Option<ReceiverQueue>,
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

    #[error("duplicate native delivery route")]
    DuplicateNativeRoute { span: Range<usize> },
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
    invocation_env: Option<String>,
    session_env: Option<String>,
    #[serde(default)]
    shared_server_conversations: bool,
    #[serde(default)]
    native_routes: Vec<Spanned<NativeRoute>>,
    receiver_queue: Option<ReceiverQueue>,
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

        let mut seen = HashSet::new();
        for route in &definition.native_routes {
            if !seen.insert(*route.get_ref()) {
                return Err(AgentDefinitionError::DuplicateNativeRoute { span: route.span() });
            }
        }

        Ok(Self {
            version: definition.version,
            id: AgentRuntimeId(definition.id.into_inner()),
            display_name: definition.display_name.into_inner(),
            invocation_env: definition.invocation_env,
            session_env: definition.session_env,
            shared_server_conversations: definition.shared_server_conversations,
            native_routes: definition
                .native_routes
                .into_iter()
                .map(Spanned::into_inner)
                .collect(),
            receiver_queue: definition.receiver_queue,
        })
    }
}

/// Load the definitions embedded in the crate.
pub fn bundled_definitions() -> Result<[AgentDefinition; 3], AgentDefinitionError> {
    Ok([
        AgentDefinition::parse(include_str!("../definitions/claude-code.toml"))?,
        AgentDefinition::parse(include_str!("../definitions/codex.toml"))?,
        AgentDefinition::parse(include_str!("../definitions/agy.toml"))?,
    ])
}

fn decode<T: DeserializeOwned>(source: &str) -> Result<T, AgentDefinitionError> {
    toml::from_str(source).map_err(|error| AgentDefinitionError::Toml {
        span: error.span(),
        message: error.message().into(),
    })
}
