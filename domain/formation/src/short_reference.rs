//! Eight-digit selectors for generated, immutable IDs.

/// A normalized abbreviated identifier, interpreted by a typed command target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShortReference(u32);

impl ShortReference {
    /// Represent four bytes of externally supplied randomness.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 4]) -> Self {
        Self(u32::from_be_bytes(bytes))
    }

    /// Extract the abbreviated reference from a generated Message ID.
    #[must_use]
    pub fn from_message_id(id: &str) -> Option<Self> {
        Self::from_generated_id(id, "message:message-write-", 64)
    }

    /// Extract the abbreviated reference from a generated Task ID.
    #[must_use]
    pub fn from_task_id(id: &str) -> Option<Self> {
        Self::from_generated_id(id, "task:assign-", 32)
    }

    /// Extract the reference of a generated Member.
    #[must_use]
    pub fn from_member_id(id: &str) -> Option<Self> {
        Self::from_generated_id(id, "member-", 64)
    }

    /// Extract the reference of a generated Team.
    #[must_use]
    pub fn from_team_id(id: &str) -> Option<Self> {
        Self::from_generated_id(id, "run:start-", 32)
    }

    fn from_generated_id(id: &str, prefix: &str, digits: usize) -> Option<Self> {
        let suffix = id.strip_prefix(prefix)?;
        if suffix.len() != digits
            || !suffix
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return None;
        }
        Self::parse(suffix.get(..8)?)
    }

    /// Parse exactly eight ASCII hexadecimal digits.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value.len() != 8 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(value, 16).ok().map(Self)
    }
}

impl std::fmt::Display for ShortReference {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:08x}", self.0)
    }
}
