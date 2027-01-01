//! Antigravity CLI observations before live caller verification.

use std::{
    io::{self, Read},
    time::Duration,
};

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
    pub idle: bool,
    /// A tool approval is on screen.
    pub approval_shown: bool,
    /// Time until the current model's quota resets while none of it remains.
    pub quota_resets_in: Option<Duration>,
}

#[derive(Deserialize)]
struct StatusInput {
    #[serde(deserialize_with = "Option::deserialize")]
    conversation_id: Option<String>,
    agent_state: Option<String>,
    tool_confirmation_pending: Option<bool>,
    // Quota is display evidence. An unfamiliar shape must not reject the status.
    #[serde(default)]
    model: serde_json::Value,
    #[serde(default)]
    quota: serde_json::Value,
}

impl StatusInput {
    fn quota_resets_in(&self) -> Option<Duration> {
        let quota = self.quota.get(self.model["quota_bucket"].as_str()?)?;
        let exhausted = quota["remaining_fraction"].as_f64()? <= 0.0;
        let seconds = quota["reset_in_seconds"].as_u64()?;
        (exhausted && seconds > 0).then(|| Duration::from_secs(seconds))
    }
}

impl StatusObservation {
    /// Read only the current conversation. A null or empty ID clears it.
    ///
    /// # Errors
    /// Rejects malformed or oversized input, a missing conversation field,
    /// and invalid conversation identifiers.
    pub fn read(input: impl Read) -> Result<Self, ObservationReadError> {
        let status: StatusInput = read_observation(input)?;
        let quota_resets_in = status.quota_resets_in();
        let conversation_id = status.conversation_id.filter(|id| !id.is_empty());
        if conversation_id.as_deref().is_some_and(|id| !valid_id(id)) {
            return Err(ObservationReadError::InvalidConversation);
        }
        Ok(Self {
            conversation_id,
            idle: status.agent_state.as_deref() == Some("idle"),
            approval_shown: status.tool_confirmation_pending == Some(true),
            quota_resets_in,
        })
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NoticeInput {
    #[serde(flatten)]
    hook: HookInput,
    invocation_num: u64,
    last_user_input: String,
}

/// Hook evidence for a notice already admitted to a separately verified receiver.
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeInvocation {
    conversation_id: String,
    notice: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    later: bool,
}

impl NoticeInvocation {
    /// Read the exact input of a top-level invocation.
    /// # Errors
    /// Rejects malformed input and hooks without a matching root conversation or notice.
    pub fn read(input: impl Read) -> Result<Self, ObservationReadError> {
        let input: NoticeInput = read_observation(input)?;
        let hook = input.hook;
        if !valid_id(&hook.conversation_id)
            || hook.root_conversation_id.as_deref() != Some(hook.conversation_id.as_str())
        {
            return Err(ObservationReadError::InvalidConversation);
        }
        if hook.hook_event_name != HookEvent::PreInvocation || input.last_user_input.is_empty() {
            return Err(ObservationReadError::InvalidInput);
        }
        Ok(Self {
            conversation_id: hook.conversation_id,
            notice: input.last_user_input,
            later: input.invocation_num != 0,
        })
    }

    /// Later invocations can supply evidence, but cannot retrieve input.
    pub fn is_later(&self) -> bool {
        self.later
    }

    pub fn notice(&self) -> &str {
        &self.notice
    }

    /// Compare the input with the exact notice submitted for the receiver.
    pub fn matches(&self, conversation_id: &str, notice: &str) -> bool {
        self.conversation_id == conversation_id && self.notice == notice
    }

    /// Select a pending delivery for the conversation named in the hook.
    pub fn conversation_id(&self) -> &str {
        &self.conversation_id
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
