//! Eight-digit selectors for generated, immutable IDs.

/// A normalized abbreviated identifier, interpreted by a typed command target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShortReference(u32);

impl ShortReference {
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
