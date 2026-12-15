## Decisions

Map only the Team directory cursor rejection to the first-page recovery command. Keep the same authority, machine and page-size filters without echoing the rejected token.

Identify known ledger errors by status and stable code in the RPCs that emit them. Never classify a connection failure as a rejection. For oversized Reports use the local UTF-8 byte count and the existing server limit, then show the original write command and Command ID after explaining that the caller must provide shortened input. Never echo the body.

Distinguish a missing Role addition capability after successful wire negotiation from wire incompatibility and RPC failures. Keep the public code, exit status and local version check. Ask the Operator to update the server before retrying.

Use allowlisted error codes for reader state, ledger I/O and history reconstruction. Keep the distinct code for an ended Team scoped to established authority. Derive target seat failures from the authorized writer or the current selection check and retain the identity-pending detail.

Keep retirement refusal separate from connection loss. The host reports a safe refusal only after verifying the preparation was rejected or the old generation was released. Preserve the uncertain outcome path whenever publication or release cannot be confirmed.

When placement discovery cannot authenticate the caller's current seat, return the ordinary selection refusal. Only reads with established authority can expose a Ledger diagnosis. The client shares the Server replacement retry classification for transient reader-gate responses. After confirmed retirement, a replacement either waits for the new generation to pass its check or reports a definitive unsupported capability. The old child's retirement remains recorded while the new child waits.
