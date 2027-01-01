//! Pure correspondence rules shared by storage and the command boundary.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{MemberId, RoleId, RunId};

#[derive(Serialize, Deserialize)]
#[serde(remote = "RunId")]
struct MessageTeamId(String);

/// The maximum size of an accepted private Message body.
pub const MESSAGE_BODY_LIMIT: usize = 16 * 1024;

/// A direct Message stopped before input because its agent was not observed.
pub const DIRECT_AGENT_UNAVAILABLE: &str =
    "The Worker could not identify the agent in the recipient's window.";

/// A direct Message stopped before input because the recipient is mid-turn.
/// It waits for the turn to end, which is not a delivery problem to report.
pub const DIRECT_RECEIVER_BUSY: &str = "The recipient is working on another turn.";

/// Final read-only outcome when the Codex endpoint stays unavailable.
pub const CODEX_ENDPOINT_CONFIRMATION_EXPIRED: &str =
    "Could not confirm input before the Codex endpoint wait expired.";

/// Whether two Teams have the same owning Operator for correspondence.
#[must_use]
pub fn same_message_owner(source: Option<&str>, target: Option<&str>) -> bool {
    source.is_some_and(|owner| !owner.trim().is_empty() && target == Some(owner))
}

/// A stable mailbox identity. Role and pane changes do not rename a mailbox.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageEndpoint {
    #[serde(with = "MessageTeamId")]
    pub team: RunId,
    pub member: MemberId,
}

/// A mailbox and the particular committed placement authorized for a write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePlacement {
    pub endpoint: MessageEndpoint,
    pub role: RoleId,
    pub epoch: String,
}

/// Routes resolved within the verified sender's authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageRoute {
    OwnCoordinator,
    TeamCoordinator(#[serde(with = "MessageTeamId")] RunId),
    OwnMember(MemberId),
}

impl MessageRoute {
    /// Determine the Team to inspect after establishing the acting seat.
    #[must_use]
    pub fn team<'a>(&'a self, source: &'a RunId) -> &'a RunId {
        match self {
            Self::TeamCoordinator(team) => team,
            Self::OwnCoordinator | Self::OwnMember(_) => source,
        }
    }

    /// Resolve the allowed role before looking up its current occupant.
    #[must_use]
    pub fn allows(
        &self,
        same_team: bool,
        same_owner: bool,
        source_is_coordinator: bool,
        sender: &MemberId,
    ) -> bool {
        match self {
            Self::OwnCoordinator => same_team,
            Self::OwnMember(member) => same_team && (source_is_coordinator || member != sender),
            Self::TeamCoordinator(_) => same_team || (same_owner && source_is_coordinator),
        }
    }
}

/// Why the supplied text cannot be a Message body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum MessageBodyError {
    #[error("the Message body exceeds 16 KiB")]
    TooLarge,
    #[error("the Message body is blank")]
    Blank,
}

impl MessageBodyError {
    /// Check a decoded body without reproducing it in an error.
    ///
    /// # Errors
    /// Returns the first applicable input rejection.
    pub fn validate(body: &str) -> Result<(), Self> {
        if body.len() > MESSAGE_BODY_LIMIT {
            return Err(Self::TooLarge);
        }
        if body.trim().is_empty() {
            return Err(Self::Blank);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_coordinators_can_address_other_teams_under_the_same_owner() {
        let sender = MemberId("sender".into());
        let route = MessageRoute::TeamCoordinator(RunId("run:other".into()));
        assert!(route.allows(true, true, false, &sender));
        assert!(route.allows(false, true, true, &sender));
        assert!(!route.allows(false, true, false, &sender));
        assert!(!route.allows(false, false, true, &sender));
        let peer = MessageRoute::OwnMember(MemberId("peer".into()));
        assert!(peer.allows(true, true, false, &sender));
        assert!(!peer.allows(false, true, true, &sender));
        let own = MessageRoute::OwnMember(sender.clone());
        assert!(!own.allows(true, true, false, &sender));
        assert!(own.allows(true, true, true, &sender));
    }

    #[test]
    fn body_limits_use_utf8_bytes_and_omit_text_on_rejection() {
        assert_eq!(
            MessageBodyError::validate("  \n"),
            Err(MessageBodyError::Blank)
        );
        let full = "é".repeat(MESSAGE_BODY_LIMIT / 2);
        assert_eq!(MessageBodyError::validate(&full), Ok(()));
        assert_eq!(
            MessageBodyError::validate(&(full + "a")),
            Err(MessageBodyError::TooLarge)
        );
    }
}
