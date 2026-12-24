//! The stored session binding for Claude in an operating-system terminal.

use std::{
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

/// Identifies a Claude process instance and its conversation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlainClaudeSession<'a> {
    pub pid: NonZeroU32,
    pub start: NonZeroU64,
    pub conversation: &'a str,
}

impl<'a> PlainClaudeSession<'a> {
    /// Definitive refusal for an offer to the previous conversation of this process.
    pub const ADVANCED_BEFORE_INPUT: &'static str =
        "Claude changed conversation in the same process before input.";

    pub const PREFIX: &'static str = "claude:tty:";

    pub fn parse(binding: &'a str) -> Option<Self> {
        let mut fields = binding.strip_prefix(Self::PREFIX)?.splitn(3, ':');
        let pid = fields.next()?.parse().ok()?;
        let start = fields.next()?.parse().ok()?;
        let conversation = fields.next().filter(|value| !value.is_empty())?;
        Some(Self {
            pid,
            start,
            conversation,
        })
    }

    pub fn continues(self, previous: Self) -> bool {
        self.pid == previous.pid
            && self.start == previous.start
            && self.conversation != previous.conversation
    }
}

impl fmt::Display for PlainClaudeSession<'_> {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            output,
            "{}{}:{}:{}",
            Self::PREFIX,
            self.pid,
            self.start,
            self.conversation
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_binding_and_checks_process_generation() {
        let binding = "claude:tty:42:123:original";
        let original = PlainClaudeSession::parse(binding).unwrap();
        assert_eq!(original.to_string(), binding);
        assert!(!original.continues(original));
        assert!(
            PlainClaudeSession::parse("claude:tty:42:123:cleared")
                .unwrap()
                .continues(original)
        );
        assert!(
            !PlainClaudeSession::parse("claude:tty:42:124:cleared")
                .unwrap()
                .continues(original)
        );
        assert!(
            !PlainClaudeSession::parse("claude:tty:43:123:cleared")
                .unwrap()
                .continues(original)
        );
        for malformed in [
            "claude:tty:0:123:abc",
            "claude:tty:1:0:abc",
            "claude:tty:1:123:",
        ] {
            assert!(PlainClaudeSession::parse(malformed).is_none());
        }
    }
}
