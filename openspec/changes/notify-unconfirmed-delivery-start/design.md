## Context

Native Claude socket writes can finish before the user input reaches the
conversation. Provider transcript queue records do not prove non-submission.

## Goals / Non-Goals

**Goals:** Preserve the handoff and record a single notice when the receiving
process has verifiably exited without a matching start Receipt.

**Non-Goals:** Automatic resubmission, new seating authority, a transcript
scanner, or an elapsed-time fallback for an unobservable process.

## Decisions

- Identify the original process by its Node and verified process generation.
  Use existing agent capabilities and handoff evidence where they identify the
  route. Use an explicit handoff fact only where that evidence is insufficient.
- Confirm that exact process generation has ended. A new conversation in the
  same process, a missing observation, and a disconnected Worker do not prove
  exit. The first successful process check after a restart can establish
  that the saved process generation has ended. Run the bounded checks over
  the Delivery stream outside observation and heartbeat responses.
- Give a matching start Receipt the existing short Hook forwarding retry
  budget after verified exit. Use five seconds, the existing maximum Worker
  Hook forwarding retry delay. A valid Receipt may still arrive after that
  interval. If the Worker still has pending Receipts, the exit check can wait
  up to another 60 seconds for them to drain. The existing forwarding backoff
  is capped at five seconds, allowing multiple attempts before the exit report.
  Register a hidden candidate with the handoff under the same Ledger writer.
  Make it deliverable only if a start Receipt has not suppressed it. Reuse its
  stable ID after a lost commit acknowledgement. Acknowledge a valid late Receipt and withdraw
  the notice if it can still be stopped. Wake the recipient through normal
  delivery when the exit is recorded. Normal dispatch after reconnect also
  picks up a committed notice.
- Use the existing Ledger and notice tables. Preserve historical handoff
  semantics and accept the established routing behavior for other providers
  and owned launches.

## Risks / Trade-offs

A handoff can remain unconfirmed indefinitely when there is no way to verify
that the process ended. If the Worker dies after the socket write and before
the handoff is recorded, the Ledger has no process evidence to check when
the receiving process also dies. The notice describes missing start evidence
and tells the sender how to check the original conversation before resending.
