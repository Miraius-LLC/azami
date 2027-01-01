//! The start hook that Claude Code launches use on every platform.

use std::time::Duration;

use uuid::Uuid;

/// The hidden entry Claude Code runs to report a launch's first conversation.
pub(crate) const HOOK: &str = "--azami-managed-claude-start";
/// The longest wait for one report once its hook is connected.
pub(crate) const FRAME_BUDGET: Duration = Duration::from_millis(500);

/// Read the conversation from a start hook's input.
pub(crate) fn launch_session(bytes: &[u8]) -> Option<String> {
    let session = azami_cli::read_claude_launch_start(bytes)?;
    Uuid::parse_str(&session).ok()?;
    Some(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_session_start_and_resume_require_a_concrete_conversation() {
        let session = Uuid::new_v4().to_string();
        let hook = |event: &str, source: &str, id: &str| {
            serde_json::json!({"hook_event_name": event, "source": source, "session_id": id})
                .to_string()
        };
        for source in ["startup", "resume"] {
            let payload = hook("SessionStart", source, &session);
            assert_eq!(
                launch_session(payload.as_bytes()),
                Some(session.clone()),
                "{source}"
            );
        }
        for (event, source, id) in [
            ("SessionStart", "clear", session.as_str()),
            ("SessionStart", "fork", session.as_str()),
            ("UserPromptSubmit", "startup", session.as_str()),
            ("SessionStart", "resume", ""),
            ("SessionStart", "startup", "unknown"),
        ] {
            assert!(launch_session(hook(event, source, id).as_bytes()).is_none());
        }
    }
}
