use serde::{Deserialize, Serialize};
use thiserror::Error;

/// An exact, validated Team name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TeamName(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("Use 1 to 63 lowercase ASCII letters or digits separated by single hyphens.")]
pub struct TeamNameError;

impl TeamName {
    /// Parses a name without trimming or changing its spelling.
    ///
    /// # Errors
    /// Returns an error for input outside the Team name grammar.
    pub fn parse(value: &str) -> Result<Self, TeamNameError> {
        value.to_owned().try_into()
    }

    /// Parse a Team address, normalizing hexadecimal references without relaxing name creation.
    ///
    /// # Errors
    /// Returns an error for input outside the Team name or reference grammar.
    pub fn parse_selector(value: &str) -> Result<Self, TeamNameError> {
        match crate::ShortReference::parse(value) {
            Some(reference) => Ok(Self(reference.to_string())),
            None => Self::parse(value),
        }
    }

    /// Match a literal name or the short reference of a generated Team ID.
    #[must_use]
    pub fn matches_selector(&self, id: &crate::RunId, name: Option<&Self>) -> bool {
        name == Some(self)
            || crate::ShortReference::parse(self.as_str())
                .is_some_and(|short| crate::ShortReference::from_team_id(&id.0) == Some(short))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for TeamName {
    type Error = TeamNameError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() <= 63
            && value.split('-').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
        {
            Ok(Self(value))
        } else {
            Err(TeamNameError)
        }
    }
}

impl From<TeamName> for String {
    fn from(name: TeamName) -> Self {
        name.0
    }
}

#[cfg(test)]
mod tests {
    use super::TeamName;

    #[test]
    fn names_keep_their_exact_valid_spelling() {
        for valid in ["a", "0", "review-1", &"a".repeat(63)] {
            assert_eq!(TeamName::parse(valid).unwrap().as_str(), valid);
        }
        for invalid in [
            "",
            "-a",
            "a-",
            "a--b",
            "a b",
            "A",
            "é",
            "a_",
            &"a".repeat(64),
        ] {
            assert!(TeamName::parse(invalid).is_err(), "{invalid:?}");
        }
    }
}
