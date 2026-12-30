//! Stable codes for direct delivery decisions, with compatibility for older rows.

use std::fmt::Write as _;

use super::{
    CODEX_THREAD_MISSING, CODEX_WORKER_DISCONNECTED, DIRECT_WINDOW_MISSING, MOVED_SEAT_REASON,
};
use azami_formation::{
    PlainClaudeSession,
    message::{CODEX_ENDPOINT_CONFIRMATION_EXPIRED, DIRECT_AGENT_UNAVAILABLE},
};

const REASONS: &[(&str, &str)] = &[
    ("direct_window_missing", DIRECT_WINDOW_MISSING),
    ("direct_agent_unavailable", DIRECT_AGENT_UNAVAILABLE),
    ("codex_thread_missing", CODEX_THREAD_MISSING),
    ("direct_seat_moved", MOVED_SEAT_REASON),
    (
        "direct_input_unconfirmed",
        crate::ledger::input_expiry::REASON,
    ),
    (
        "claude_advanced_before_input",
        PlainClaudeSession::ADVANCED_BEFORE_INPUT,
    ),
    (
        "codex_endpoint_confirmation_expired",
        CODEX_ENDPOINT_CONFIRMATION_EXPIRED,
    ),
    ("direct_worker_disconnected", CODEX_WORKER_DISCONNECTED),
];

pub(in crate::ledger) fn code(reason: &str) -> &str {
    REASONS
        .iter()
        .find_map(|(code, text)| (*text == reason).then_some(*code))
        .unwrap_or(reason)
}

pub(in crate::ledger::messages) fn text(reason: &str) -> &str {
    REASONS
        .iter()
        .find_map(|(code, text)| (*code == reason).then_some(*text))
        .unwrap_or(reason)
}

pub(in crate::ledger::messages) fn display(reason: String) -> String {
    REASONS
        .iter()
        .find_map(|(code, text)| (*code == reason).then_some(*text))
        .map_or(reason, str::to_owned)
}

/// Match codes and preexisting English rows without rewriting the Ledger.
/// The expression is assembled only from static column names and catalog entries.
pub(super) fn sql(column: &'static str) -> String {
    let mut expression = format!("CASE {column}");
    for (code, text) in REASONS {
        write!(
            expression,
            " WHEN '{}' THEN '{code}'",
            text.replace('\'', "''")
        )
        .expect("formatting a String cannot fail");
    }
    write!(expression, " ELSE {column} END").expect("formatting a String cannot fail");
    expression
}
