# Design

## Context

The no-Operator create path already pins a local source and opens the
enrolled Worker client in `apps/azami/src/main.rs` at
`create_from_enrolled_pane`. The Server's `read_picker_view` rejects an
absent current binding with the same error that `start_run` returns for a
proposed coordinator that differs from the verified source. An explicit
source Team also takes a different authority path. The reported terminal
error does not identify which branch fired.

Task creation reports the outcome of offering an already-recorded Task
to a Worker. The separate Team delivery summary reports
`input_outcome_unknown` for admitted unresolved input without a Receipt
(`domain/formation/src/run/recovery.rs`). The fenced Codex adapter
`submit_legacy_codex` in `apps/worker/src/delivery.rs` discards the
distinction between accepted, awaiting pickup, and uncertain replies.
That path emits a Worker Receipt only for confirmed handoff, so an
otherwise successful Task can depend entirely on the turn-start hook.
This establishes a code path for the symptom. The affected deliveries'
route and Receipt state still need incident evidence.

## Goals / Non-Goals

- Keep the enrolled first-create path available with a verified source and
  actionable refusal for a missing observation.
- Settle the existing Task Delivery from exact evidence and preserve
  separate queue, handoff, and turn-start semantics.
- Keep the authority of explicit Operator and seated follow-on commands,
  the existing deadlines, and the single admitted input. No new Ledger
  event, migration, wire field, or background scan.

## Decisions

Start with the enrolled CLI acceptance fixture. Hold publishing the
source observation behind a readiness signal, exercise the refused read,
then publish the same source. Verify exact source and coordinator checks
also at the writer. If the incident follows this path, split absent
evidence from a confirmed source mismatch at the picker preflight and
reuse the existing observation-unavailable failure contract. Base a
change to authority selection on a reproducing invocation with the
original selector shape.

For fenced Codex Tasks submitted over a socket, inspect the latest turn
once on the same connection and within the existing submission deadline.
Require the exact client input ID and recheck the bound target before
recording handoff. If the latest turn lacks that ID, leave the existing
hook Receipt path to confirm a later start. Both paths use the original
admission. If the incident instead traces to a matching hook being rejected
or lost, fix that step in the existing Receipt path and retain the exact
evidence tests. Preserve the accepted Task result and its existing
Command ID. Queue acceptance alone does not establish pickup.

## Risks / Trade-offs

An observation can lag enrollment. Creating a Team without that
observation would remove the caller and target check that makes this
authority narrow. An unresolved delivery can already have entered a
conversation. Keep read-only reconciliation bounded by the existing
deadline and leave the result unconfirmed if the exact evidence cannot
be established.
