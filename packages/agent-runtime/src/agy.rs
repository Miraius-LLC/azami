//! Antigravity CLI hook observation before live caller verification.

use std::io::{self, Read};

use serde::Deserialize;
use thiserror::Error;

const MAX_HOOK_BYTES: usize = 64 * 1024;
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
pub enum HookReadError {
    #[error("could not read the Antigravity hook input")]
    Read(#[source] io::Error),
    #[error("Antigravity hook input exceeds its size limit")]
    TooLarge,
    #[error("invalid or unsupported Antigravity hook input")]
    InvalidInput,
    #[error("invalid Antigravity top-level conversation")]
    InvalidConversation,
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
        let mut bytes = Vec::new();
        input
            .take(MAX_HOOK_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(HookReadError::Read)?;
        if bytes.len() > MAX_HOOK_BYTES {
            return Err(HookReadError::TooLarge);
        }
        let hook: HookInput =
            serde_json::from_slice(&bytes).map_err(|_| HookReadError::InvalidInput)?;
        let id = &hook.conversation_id;
        if id.is_empty()
            || id.len() > MAX_CONVERSATION_BYTES
            || id.trim() != id
            || id.chars().any(char::is_control)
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
