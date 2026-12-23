//! External session identity at the ownership boundary.

/// Target namespace reserved for owned launches observed independently of terminal panes.
pub const NATIVE_LAUNCH_TARGET_PREFIX: &str = "native-launch:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnedSessionProvider {
    Codex,
    Antigravity,
}

impl OwnedSessionProvider {
    #[must_use]
    pub fn session_id(self, launch_id: &str) -> String {
        let provider = self.runtime();
        format!("owned:{provider}:{launch_id}")
    }

    #[must_use]
    pub const fn runtime(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
}

/// Classifies the reserved form without authorizing the named launch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExternalSession<'a> {
    Native,
    Owned {
        provider: OwnedSessionProvider,
        launch_id: &'a str,
    },
    InvalidOwned,
}

impl<'a> ExternalSession<'a> {
    #[must_use]
    pub fn classify(session: &'a str) -> Self {
        let Some(reserved) = session.strip_prefix("owned:") else {
            return Self::Native;
        };
        let Some((provider, launch_id)) = reserved.split_once(':') else {
            return Self::InvalidOwned;
        };
        let provider = match provider {
            "codex" => OwnedSessionProvider::Codex,
            "antigravity" => OwnedSessionProvider::Antigravity,
            _ => return Self::InvalidOwned,
        };
        if launch_id.len() != 32
            || !launch_id
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Self::InvalidOwned;
        }
        Self::Owned {
            provider,
            launch_id,
        }
    }

    #[must_use]
    pub const fn is_native(self) -> bool {
        matches!(self, Self::Native)
    }

    #[must_use]
    pub const fn is_owned_codex(self) -> bool {
        matches!(
            self,
            Self::Owned {
                provider: OwnedSessionProvider::Codex,
                ..
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_malformed_and_unknown_owned_identities_in_the_reserved_namespace() {
        let id = "0123456789abcdef0123456789abcdef";
        let session = OwnedSessionProvider::Codex.session_id(id);
        assert_eq!(
            ExternalSession::classify(&session),
            ExternalSession::Owned {
                provider: OwnedSessionProvider::Codex,
                launch_id: id,
            }
        );
        assert_eq!(
            ExternalSession::classify("manual-session"),
            ExternalSession::Native
        );
        for invalid in [
            "owned:",
            "owned:codex:",
            "owned:codex:bad",
            "owned:other:0123456789abcdef0123456789abcdef",
        ] {
            assert_eq!(
                ExternalSession::classify(invalid),
                ExternalSession::InvalidOwned
            );
        }
    }
}
