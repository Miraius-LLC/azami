//! The stored conversation binding used for verified Claude sessions.

use azami_plugin::SessionId;

// The same bytes identify existing seats, offers, and admission evidence.
const STORED_SOURCE: &str = "herdr:claude";
const AGENT: &str = "claude";

#[cfg(unix)]
pub(crate) fn encode(session: &str) -> SessionId {
    SessionId(serde_json::json!([STORED_SOURCE, AGENT, session]).to_string())
}

pub(crate) fn parse(binding: &SessionId) -> Option<String> {
    let [source, agent, session] = serde_json::from_str::<[String; 3]>(&binding.0).ok()?;
    (source == STORED_SOURCE && agent == AGENT).then_some(session)
}

/// Check that a configured Claude session names the current native binding.
#[cfg(unix)]
pub fn matches_claude_session(binding: &SessionId, session: &str) -> bool {
    !session.is_empty() && *binding == encode(session)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn reads_and_preserves_the_stored_claude_binding() {
        let stored = SessionId(r#"["herdr:claude","claude","legacy-session"]"#.into());
        assert_eq!(parse(&stored).as_deref(), Some("legacy-session"));
        assert_eq!(encode("legacy-session"), stored);
        assert!(matches_claude_session(&stored, "legacy-session"));
        assert!(!matches_claude_session(&stored, "replacement-session"));
        assert_eq!(
            parse(&SessionId(
                r#"["herdr:codex","codex","legacy-session"]"#.into()
            )),
            None
        );
    }
}
