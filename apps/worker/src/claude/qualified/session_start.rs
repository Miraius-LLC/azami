//! Match a Claude hook to the current conversation and an OS-verified launch.

/// Match the launch and conversation independently. Each caller supplies launch
/// evidence obtained from the operating system and scoped to the current window.
pub fn matches_claude_session<Launch: Eq>(
    expected_launch: &Launch,
    observed_launch: &Launch,
    current_session: &str,
    hook_session: &str,
) -> bool {
    expected_launch == observed_launch
        && !current_session.is_empty()
        && current_session == hook_session
}

#[cfg(test)]
mod tests {
    use super::matches_claude_session;

    #[test]
    fn a_hook_matches_only_the_current_conversation_of_its_launch() {
        let launch = (42, 1);
        let next_generation = (42, 2);
        let neighbor = (43, 1);
        assert!(matches_claude_session(&launch, &launch, "first", "first"));
        assert!(matches_claude_session(
            &launch, &launch, "resumed", "resumed"
        ));
        assert!(!matches_claude_session(
            &launch, &launch, "resumed", "first"
        ));
        assert!(!matches_claude_session(
            &launch,
            &next_generation,
            "resumed",
            "resumed"
        ));
        assert!(!matches_claude_session(
            &launch, &neighbor, "resumed", "resumed"
        ));
        assert!(!matches_claude_session(&launch, &launch, "", ""));
    }
}
