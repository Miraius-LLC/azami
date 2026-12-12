## Decisions

- Serialize cancellation with Reports, Delivery admission, and Run end through
  the existing ledger transaction. Record the verified actor, command ID and
  reason in a versioned Assignment cancellation Event. Use the ledger reader
  registry to gate the new Event and preserve the existing migration history.
- Keep cancellation and Delivery abandonment separate. A still-unresolved
  admission blocks cancellation and identifies the Delivery. The Operator can
  explicitly record an unknown outcome after the existing lease and grace period.
  Cancellation preserves the recorded evidence and blocks new admissions.
- Keep Assignment close as acceptance of a recorded Result Report. A canceled
  Assignment counts as terminal for Run end and rejects new Reports.

## Risks / Trade-offs

- An Operator may need two explicit operations to cancel after an unknown
  handoff. Keeping the unknown outcome explicit preserves the evidence and lease.
- A live older reader can delay cancellation until it retires. Existing Event
  versions and rows remain readable by the new server.
