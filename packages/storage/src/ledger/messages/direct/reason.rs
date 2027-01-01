//! Stable reason markers already stored by released Ledger writers.

use azami_formation::message::{
    CODEX_ENDPOINT_CONFIRMATION_EXPIRED, DIRECT_AGENT_UNAVAILABLE, DIRECT_RECEIVER_BUSY,
};

pub(in crate::ledger) const WINDOW_MISSING: &str =
    "The recipient's seated window is no longer available.";
pub(in crate::ledger) const AGENT_UNAVAILABLE: &str =
    "The Worker could not identify the agent in the recipient's window.";
pub(in crate::ledger) const RECEIVER_BUSY: &str = "The recipient is working on another turn.";
pub(in crate::ledger) const CODEX_THREAD_MISSING: &str =
    "The recipient's Codex conversation could not be verified.";
pub(in crate::ledger) const SEAT_MOVED: &str =
    "The recipient's seat changed before delivery was confirmed.";
pub(in crate::ledger) const INPUT_UNCONFIRMED: &str =
    "Could not confirm input in the original conversation.";
pub(super) const CLAUDE_ADVANCED: &str =
    "Claude changed conversation in the same process before input.";
pub(in crate::ledger) const CODEX_ENDPOINT_EXPIRED: &str =
    "Could not confirm input before the Codex endpoint wait expired.";
pub(super) const WORKER_DISCONNECTED: &str = "The Worker disconnected before confirming input.";

const PRESENTATION: &[(&str, &str)] = &[
    (WINDOW_MISSING, super::DIRECT_WINDOW_MISSING),
    (AGENT_UNAVAILABLE, DIRECT_AGENT_UNAVAILABLE),
    (RECEIVER_BUSY, DIRECT_RECEIVER_BUSY),
    (
        CODEX_THREAD_MISSING,
        "The recipient's Codex conversation could not be verified.",
    ),
    (
        SEAT_MOVED,
        "The recipient's seat changed before delivery was confirmed.",
    ),
    (
        INPUT_UNCONFIRMED,
        "Could not confirm input in the original conversation.",
    ),
    (
        CLAUDE_ADVANCED,
        "Claude changed conversation in the same process before input.",
    ),
    (CODEX_ENDPOINT_EXPIRED, CODEX_ENDPOINT_CONFIRMATION_EXPIRED),
    (
        WORKER_DISCONNECTED,
        "The Worker disconnected before confirming input.",
    ),
];

pub(super) fn from_worker(reason: &str) -> &str {
    match reason {
        DIRECT_AGENT_UNAVAILABLE => AGENT_UNAVAILABLE,
        DIRECT_RECEIVER_BUSY => RECEIVER_BUSY,
        CODEX_ENDPOINT_CONFIRMATION_EXPIRED => CODEX_ENDPOINT_EXPIRED,
        _ => reason,
    }
}

/// Whether the delivery waits for a short retry instead of failing.
pub(super) fn holds(marker: &str) -> bool {
    matches!(marker, AGENT_UNAVAILABLE | RECEIVER_BUSY)
}

/// The reason a sender sees. Waiting for the recipient's turn needs none.
pub(in crate::ledger::messages) fn sender_reason(stage: &str, marker: String) -> Option<String> {
    (stage != "waiting" || marker != RECEIVER_BUSY).then(|| display_owned(marker))
}

pub(in crate::ledger::messages) fn display(marker: &str) -> &str {
    PRESENTATION
        .iter()
        .find_map(|(stored, text)| (*stored == marker).then_some(*text))
        .unwrap_or(marker)
}

fn display_owned(marker: String) -> String {
    let text = display(&marker);
    if text == marker {
        marker
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_delivery_markers_keep_the_existing_ledger_values() {
        assert_eq!(
            [
                WINDOW_MISSING,
                AGENT_UNAVAILABLE,
                RECEIVER_BUSY,
                CODEX_THREAD_MISSING,
                SEAT_MOVED,
                INPUT_UNCONFIRMED,
                CLAUDE_ADVANCED,
                CODEX_ENDPOINT_EXPIRED,
                WORKER_DISCONNECTED,
            ],
            [
                "The recipient's seated window is no longer available.",
                "The Worker could not identify the agent in the recipient's window.",
                "The recipient is working on another turn.",
                "The recipient's Codex conversation could not be verified.",
                "The recipient's seat changed before delivery was confirmed.",
                "Could not confirm input in the original conversation.",
                "Claude changed conversation in the same process before input.",
                "Could not confirm input before the Codex endpoint wait expired.",
                "The Worker disconnected before confirming input.",
            ]
        );
    }
}
