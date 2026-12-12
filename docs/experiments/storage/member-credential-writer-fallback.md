+++
[[trials]]
date = "2026-12-12"
topic = "storage"
trial_kind = "latency"
title = "Primary Member credential fallback timing plan"
status = "On hold"
reason = "Host load exceeded the gate before the timed Linux SQLite and PostgreSQL cohorts could run."
anchor = "trial-records"
revisit_when = "Apply the registered low-load gate and use identical fixture digests, outcomes and the planned A/A and A/B counts."

[[trials]]
date = "2026-12-12"
topic = "storage"
trial_kind = "latency"
title = "Auxiliary SQLite Member credential fallback baseline"
status = "On hold"
reason = "One pair per condition preserved outputs and stayed below the 20 ms threshold, with no estimate of timing variation."
anchor = "trial-records"
revisit_when = "Repeat the primary protocol with the registered load gate and compare paired writer occupancy against its A/A variation and 20 ms threshold."
+++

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
the arm64 macOS cross-check host separately. Record normalized outcome,
ordered fixture digest, build hashes, OS, CPU assignment, DB version,
and host load. Apply the same low
load condition as the [Delivery recovery experiment](../server/idle-delivery-recovery-cost.md).
Retain unsuccessful trials and stop comparing if their outcomes differ.

Investigate a median increase of 20 ms or more at 10,000 Events if it
exceeds three times the median absolute A/A pair difference. Report the
absolute hold for rejected calls as well as successful ones. This
workload measures how long a queued writer could be delayed in the race.
The rate of that race in production is outside the experiment.

## SQLite cross-check on Apple silicon

On 2026-12-12, one A/B pair completed for each suffix and size on the Apple
M5 Pro host with macOS 27.2.1 and bundled SQLite. One-minute load ranged
from 3.86 to 4.02. Both revisions had the same fixture digests and
normalized outcomes. The additional seat left the requesting Member
eligible and the credential callback returned success. End and late
Receipt left the Run ended and both builds refused issuance. The late
Receipt suffix contains End followed by a Worker receipt marked as
arriving after the end. The earlier fixture attempt failed during
insertion with an invalid Delivery envelope. The retry used a matching
Delivery ID, receipt event ID, and Node in both cohorts.

| Baseline history length | Suffix | A (ms) | B (ms) | B − A (ms) |
| ---: | --- | ---: | ---: | ---: |
| 1,000 | Seating batch | 4.224 | 4.729 | +0.505 |
| 1,000 | End | 4.446 | 5.065 | +0.619 |
| 1,000 | End and late Receipt | 4.330 | 4.826 | +0.496 |
| 10,000 | Seating batch | 44.466 | 48.029 | +3.563 |
| 10,000 | End | 46.693 | 46.934 | +0.241 |
| 10,000 | End and late Receipt | 48.381 | 45.158 | −3.222 |

The observed fallback still held the writer for 45–48 ms at 10,000 Events
on B. None of the single-pair increases reached the 20 ms investigation
threshold. The release can proceed with this cross-check. The primary
x86-64 Linux SQLite and PostgreSQL 19 A/A and repeated A/B samples were
deferred before timing because host load exceeded the registered limit.
A follow-up should report the Linux samples separately from the Apple
silicon pair.

The release storage test binaries were
`a3ff39b5b9b181a00622d2d256825751347a23e085019f7f0d82152a00bff653` (A)
and `662626f7a2dfca5b7425895c4ae84b276b2e56673019332eac7420e335c487fb` (B).
The selector was
`ledger::writer_fallback_measurement::measure_writer_fallback --ignored --nocapture --test-threads=1`.
The captured sample journal SHA-256 is
`15b0ba2f98c3acb6c2437fdb66b37ca14520f3bc3d7a0d2ce4011da16ffebafd`.

The probe patches and runner use the
[shared reproduction procedure](../server/idle-delivery-recovery-cost.md#reproducing-the-cross-check).

## Trial records

- **On hold — primary fallback timing plan.** Target: `packages/storage/src/ledger.rs:785` at A `7a1da718f614780abcda738f8d6629634ac9e6e7` and `packages/storage/src/ledger.rs:786` at B `5e929567fedc28b08249ecc53005b4f51c9c7848`. Conditions: shared x86-64 Linux, SQLite and PostgreSQL 19; host load exceeded the registered limit. Result: zero completed A/A or A/B pairs; writer occupancy in milliseconds: Not measured. Reason: timing did not start under the registered load condition. Machine dependence: undetermined. Original timing log SHA-256: no timing samples were produced. Resume under the registered low-load gate with matching normalized seat outcomes and fixture digests for the three suffixes at 1,000 and 10,000 Events, six warmups, 12 A/A and 24 alternating A/B pairs per cohort, and the same writer hold boundary. Investigate a 10,000-Event median increase of at least 20 ms when it also exceeds three times the median absolute A/A difference.
- **On hold — auxiliary SQLite baseline.** Same target and commits as the primary plan. Conditions: Apple M5 Pro, macOS 27.2.1, bundled SQLite, and one-minute load 3.86–4.02; VM, CPU affinity and co-running work were not recorded. Result: one A/B pair per suffix and history size (six total), B − A from −3.222 to +3.563 ms as tabulated above; A/A: Not measured. Reason: every pair preserved the normalized outcome and none reached the 20 ms investigation threshold; one pair per condition does not establish timing variation. Machine dependence: measured on one macOS host and backend; transferability is undetermined. Original sample journal and test executable SHA-256 values appear above. Resume repeated comparison using the primary protocol and keep the Apple silicon result separate.
