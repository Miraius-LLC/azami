## Context

Worker observations already carry a stable window ID and the active Ledger seat projection has a window ID column.

## Goals

Allow seating before the first turn and keep session-based authority and input fenced until the conversation is known.

## Decisions

Use the current verified Node, pane and window for a pending selection. Store the window in the seating Event and the existing seat projection. Persist the conversation currently verified for that window under the pending placement. Worker heartbeats retry attachment based on pending seats in the existing projection. A conversation change before attachment keeps the same window eligible and the current conversation is the one attached. Hold delivery until attachment commits and preserve the current behavior of seats selected by session.

## Risks / Trade-offs

A pending seat may wait for human input. Sending the first prompt to a blank Codex window is separate work.
