## Context

Worker observations already carry a stable window ID and the active Ledger seat projection has a window ID column.

## Goals

Allow seating before the first turn and keep session-based authority and input fenced until the conversation is known.

## Decisions

Use the current verified Node, pane and window for a pending selection. Store the window in the seating Event and the existing seat projection. Persist the first conversation under the current placement and hold delivery until it is known. Preserve the current behavior of seats selected by session.

## Risks / Trade-offs

A pending seat may wait for human input. Sending the first prompt to a blank Codex window is separate work.
