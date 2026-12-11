# Member credential writer hold on full replay

## Preregistered protocol

Registered on 2026-12-12 before collecting samples. Extend the existing
[Member credential writer hold experiment](member-credential-writer-hold.md)
to measure the fallback when the Run advances through a seating batch,
Run end, or late Receipt. Compare the full-replay implementation at
`7a1da718f614780abcda738f8d6629634ac9e6e7` (A) with
`5e929567fedc28b08249ecc53005b4f51c9c7848` (B). The earlier
`099f1489` rejected a changed sequence and could not exercise the same
credential issuance outcome.

Use the existing writer probe with normalized ordered v1 payloads and
1,000 and 10,000 Events per synthetic Run. Load the snapshot just before
the exceptional suffix, and verify the same seat predicate and issuance or
rejection on A and B. For each backend use a separate disposable ledger
and the production `Storage::with_member_credential_snapshot` operation.
Measure monotonic time from writer acquisition through the return of
transaction finish, including rollback on rejection. Exclude history
generation, the upstream seat read, snapshot cloning, and lock acquisition.

Use locked release builds and the same storage fixtures on A and B.
Warm each condition six times. For each exceptional suffix and history
size, collect twelve A/A pairs and twenty-four A/B pairs per backend,
alternating A/B and B/A order. Report sample counts, median paired
difference, min and max, and descriptive p95/p99. Run one SQLite pair on
mini separately. Record normalized outcome, ordered fixture digest, build
hashes, OS, CPU assignment, DB version, and host load. Apply the same low
load condition as the [Delivery recovery experiment](../server/idle-delivery-recovery-cost.md).
Retain unsuccessful trials and stop comparing if their outcomes differ.

Investigate a median increase of 20 ms or more at 10,000 Events if it
exceeds three times the median absolute A/A pair difference. Report the
absolute hold for rejected calls as well as successful ones. This
workload measures how long a queued writer could be delayed in the race.
The rate of that race in production is outside the experiment.
