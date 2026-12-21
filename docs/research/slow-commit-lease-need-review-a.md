# Slow COMMIT and the Ledger reader lease

Need review for the [slow COMMIT TODO](../../TODO.md), using source at
`16343da` and recorded incident evidence.

## Recommendation

Keep the current renewal and stop serving when the reader cannot prove its
lease is current. Defer any new renewal or in-process recovery mechanism.
Readiness, staged failure diagnostics, and the existing restart path already
cover a transient outage. Recovery of writes still depends on the database.
The frequency of expiry and the recoverable share of the interruption are
unknown.

## Evidence

- **Reported incident.** The incident report describes database I/O waits in a development deployment around an
  NVMe temperature warning and delayed COMMIT. The repository's incident
  record documents one reader-expiry shutdown near a 19.984-second COMMIT
  warning and about 10.5 seconds from drain start to listening again. The
  transaction behind the warning and the role of storage temperature remain
  unverified. The incident provides one observed shutdown. [Incident record](../experiments/server/ledger-reader-expiry-incident.md#corroborating-source-investigation)
- **The lease already renews.** The server sleeps 10 seconds after each
  renewal. A renewal has until the current 30-second lease expires to
  obtain the same writer transaction as other Ledger writes, update the
  reader registration, and finish COMMIT. Acknowledged success extends
  the local deadline from the start of the renewal. A slow writer can delay
  renewal even when the renewal's own COMMIT is fast. A failed renewal
  leads to draining and process exit. The request guard rejects new requests
  after local expiry. [Renewal, lines 297 and 331](../../packages/storage/src/ledger/event_registry.rs#L297), [writer transaction, line 120](../../packages/storage/src/ledger.rs#L120), [request guard and shutdown, lines 180 and 645](../../apps/server/src/lib.rs#L180)

## Safety and when to revisit

The reader lease protects compatibility during a rollout. Another server can
prune an expired reader and activate Event versions that it cannot read.
Extending the deadline locally during an unconfirmed COMMIT would let that
reader keep serving without a valid registration. A longer lease would also
delay activation after a reader actually disappears. After expiry, resuming
service requires fresh admission against the active versions, as startup
already does. [Admission and activation, lines 450 and 546](../../packages/storage/src/ledger/event_registry.rs#L450)

Duplicate writes are a separate risk. Losing the COMMIT response leaves
the outcome unknown. The Ledger records a command's result range in the same
transaction as its Events and checks for it on a retry. Recovery should use
the recorded state and the original Command ID and intent where the command
supports replay. Automatically retrying an uncertain write under a fresh
Command ID can append a second logical operation. Preserve this boundary
even if recovery becomes faster. [Command replay, line 2372](../../packages/storage/src/ledger.rs#L2372),
[result range, line 2650](../../packages/storage/src/ledger.rs#L2650),
[CLI recovery](../conventions/cli.md#failure-codes-and-recovery)

If renewal failures recur, compare the logged renewal stage and remaining
budget against database recovery and readiness. Revisit only if the
database has recovered and restarting still accounts for a material part of
the interruption. The narrow question would be whether automatic readmission
while the process stays alive is worth it. Keep Ledger traffic gated until
admission succeeds, including accounting for old in-flight work. Use the
existing diagnostics and restart path in the meantime. [Server readiness and recovery](../operations/server.md#check-readiness)

Verification was limited to source and record review. No new measurements,
fault injection, automated tests, or live database checks were run.
