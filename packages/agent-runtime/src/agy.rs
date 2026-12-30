//! Antigravity CLI observations before live caller verification.

use std::io::{self, Read};

use serde::Deserialize;
use thiserror::Error;

const MAX_OBSERVATION_BYTES: usize = 64 * 1024;
const MAX_CONVERSATION_BYTES: usize = 256;

/// The hook boundary that supplied the observed conversation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum HookEvent {
    SessionStart,
    PreInvocation,
    Stop,
}

/// A top-level conversation reported by a hook. The caller still has to
/// verify the live launch and binding before using this observation.
#[derive(Debug, Eq, PartialEq)]
pub struct HookObservation {
    pub event: HookEvent,
    pub conversation_id: String,
}

#[derive(Debug, Error)]
pub enum ObservationReadError {
    #[error("could not read the Antigravity observation")]
    Read(#[source] io::Error),
    #[error("Antigravity observation exceeds its size limit")]
    TooLarge,
    #[error("invalid or unsupported Antigravity observation")]
    InvalidInput,
    #[error("invalid Antigravity top-level conversation")]
    InvalidConversation,
}

pub use ObservationReadError as HookReadError;

/// The receiver's selected conversation reported by its status callback.
/// This data alone does not attest to a process or shared-server attachment.
#[derive(Debug, Eq, PartialEq)]
pub struct StatusObservation {
    pub conversation_id: Option<String>,
}

#[derive(Deserialize)]
struct StatusInput {
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<String>,
}

impl StatusObservation {
    /// Read only the current conversation. A null or empty ID clears it.
    ///
    /// # Errors
    /// Rejects malformed or oversized input, a missing conversation field,
    /// and invalid conversation identifiers.
    pub fn read(input: impl Read) -> Result<Self, ObservationReadError> {
        let status: StatusInput = read_observation(input)?;
        let conversation_id = status.conversation_id.filter(|id| !id.is_empty());
        if conversation_id.as_deref().is_some_and(|id| !valid_id(id)) {
            return Err(ObservationReadError::InvalidConversation);
        }
        Ok(Self { conversation_id })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HookInput {
    hook_event_name: HookEvent,
    conversation_id: String,
    root_conversation_id: Option<String>,
}

impl HookObservation {
    /// Read the event and conversation while discarding bodies and paths.
    ///
    /// # Errors
    /// Rejects unreadable, oversized or unsupported input and a conversation
    /// that is invalid or identifies a subagent.
    pub fn read(input: impl Read) -> Result<Self, HookReadError> {
        let hook: HookInput = read_observation(input)?;
        let id = &hook.conversation_id;
        if !valid_id(id)
            || hook
                .root_conversation_id
                .as_ref()
                .is_some_and(|root| root != id)
        {
            return Err(HookReadError::InvalidConversation);
        }
        Ok(Self {
            event: hook.hook_event_name,
            conversation_id: hook.conversation_id,
        })
    }
}

fn read_observation<T: serde::de::DeserializeOwned>(
    input: impl Read,
) -> Result<T, ObservationReadError> {
    let mut bytes = Vec::new();
    input
        .take(MAX_OBSERVATION_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(ObservationReadError::Read)?;
    if bytes.len() > MAX_OBSERVATION_BYTES {
        return Err(ObservationReadError::TooLarge);
    }
    serde_json::from_slice(&bytes).map_err(|_| ObservationReadError::InvalidInput)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CONVERSATION_BYTES
        && id.trim() == id
        && !id.chars().any(char::is_control)
}
