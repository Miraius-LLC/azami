+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Skip ended Teams and share replay in the active directory"
status = "Adopted"
reason = "Both backends reduced prepared directory Event reads from 136,399 to 95,793 with unchanged fixture output."
anchor = "results"

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Check for ended Teams for every candidate Event"
status = "Stopped"
reason = "The SQLite warm-up stalled on the row-correlated ended-Team lookup."
revisit_when = "Rerun the 29-Team prepared directory trial only with a plan that checks once per candidate Team."
anchor = "stopped-attempts"
+++

# Skip ended Teams and share replay in the active directory

## Preregistration

Compare the Storage part of one Member's prepared directory request in
three arms: the original two-pass path, SQL exclusion of ended Teams,
and SQL exclusion with the joined Execute replay. Preserve the complete
active seat set and the directory rows supplied to application authorization.
The existing server tests cover visibility, stale proofs and page tokens.

The primary measure is the count of Event rows returned by history queries
in Prepare and Execute. Count the rows actually decoded, separately from
any rows inspected inside the database or non-Event rows. Measure wall
time for each Storage operation with a monotonic clock, then sum per pair.
Require fewer Event rows on both backends with identical active placements
and visible Team IDs. Treat a timing effect as inconclusive unless the
median paired change exceeds the largest absolute A/A difference.

Use the ignored `directory_trial` Storage tests with one disposable Ledger
per backend and a common unoptimized test binary. The original reads are
implemented in the fixture using the queries and order from `9c5aa6d6`.
The SQL-only arm uses the reading pattern of `9836b9bb`. The last arm
calls the production Storage entry point from `d4fe9396`. The fixture
preserves Event counts, ended flags and Delivery proportions per Team
from the observed distribution, with replacement IDs and payloads.
Use 29 Teams totaling 71,091 Events, up to 30,639 per Team, with 52,842
Delivery Events and 20 ended Teams. Two active seats and one ended seat
share the test binding. All reads use warm connection pools. Run
`cargo test --locked -p azami-storage --lib directory_trial -- --ignored
--nocapture --test-threads=1`, passing the isolated PostgreSQL URL in
`AZAMI_TEST_POSTGRES_URL` and `AZAMI_TEST_POSTGRES_DISPOSABLE=1`.

Warm each arm once, take five baseline A/A pairs, then ten alternating
A/B pairs per candidate on each backend. Run samples sequentially in a
shared queue slot, with no other work started by the trial. Record the
load and any other activity. A failed fixture, row count or output check
stops its series. Keep the logs of stopped series and reruns.

## Conditions

The final run uses `b7302b4fb180e88f720cfc2e52279dcd5128d801`. Its
test binary has SHA-256
`44ec15d15a05fc37306a1978ba06200cbd3af2092c6de879bb35e0679d321c39`.
It was built with Rust and Cargo 1.100.1, `CARGO_PROFILE_TEST_DEBUG=0`
and four build jobs. The samples ran on an 18-logical-CPU Apple M5 Pro
with macOS 27.3. SQLite used a temporary file on the host. PostgreSQL
19.0 ran in a dedicated arm64 VM with two vCPUs and 3 GiB, on the
`postgres:19-bookworm` image with manifest SHA-256
`4883da92f5782327992f60b6ce96c4f20040c73bad8486cf8c40f9ed4c0b578b`
and a forwarded loopback port.

The samples shared one queue slot and ran sequentially, with no other
jobs from this trial. Another job occupied a separate slot at the start.
Host 1-, 5- and 15-minute load was 20.49 / 20.21 / 17.87 at the start
and 15.41 / 19.17 / 17.81 at the end. Host and VM CPU affinity were not
set. The fixture matches the Event counts and Delivery fraction
(74.3%). It uses synthetic notice registrations, reservations, deferrals
and Message Events so payload bytes and replay work per Event may differ
from the originating Ledger.

The trial entry points are
`packages/storage/src/ledger.rs:1500`,
`packages/storage/src/ledger/member_entry.rs:123` and the
[Storage fixture](../../../packages/storage/src/ledger/member_discovery_tests/directory_trial.rs).
The baseline reproduces the original directory ID scan and per-Team
history reads, using the final candidate selector with ended filtering
disabled for its seat reads. The SQL-only arm includes the final
candidate selector with ended filtering enabled. The timing includes the
Storage transaction boundaries and fixture proof comparison. It excludes
CLI and RPC latency.

<a id="results"></a>

## Results

Both backends completed 53 samples each: three warm-ups, five A/A pairs
and ten pairs for each A/B comparison. All samples returned the same
active seat proof and visible Team IDs. Both backends returned these
Event row counts:

| Arm | Prepare | Execute | Total |
| --- | ---: | ---: | ---: |
| Original | 32,654 | 103,745 | 136,399 |
| Ended Teams excluded | 30,780 | 95,793 | 126,573 |
| Active Team replay shared in Execute | 30,780 | 65,013 | 95,793 |

Times below are the sum of Prepare and Execute wall times per observation.
A/B values are the arm medians. The paired decrease is the median of
baseline minus candidate. A/A spread is the largest absolute difference
within one baseline pair. All values are milliseconds.

| Backend | Approach | Baseline | Candidate | Paired decrease | A/A spread |
| --- | --- | ---: | ---: | ---: | ---: |
| SQLite | Ended Teams excluded | 1,165.28 | 1,035.23 | 144.31 | 205.68 |
| SQLite | Replay shared | 1,090.55 | 726.36 | 392.64 | 205.68 |
| PostgreSQL | Ended Teams excluded | 809.58 | 747.70 | 67.35 | 76.37 |
| PostgreSQL | Replay shared | 761.34 | 531.34 | 237.20 | 76.37 |

The SQL-only timing stayed within A/A variation on both backends.
The shared-replay timing exceeded it on both. The Event row reduction
holds on both backends. Timing dependence on other machines and
workloads remains unmeasured.

The [sample journal](active-team-directory.tsv) contains the 106 final
observations and 54 observations from the stopped attempt. Its SHA-256 is
`8f41c8f3e79d9b65ebda54aa23be9e66c383e38c8e2623082d13ef696b32a072`.
The final raw console log has SHA-256
`c03e38b30cdbd862781a70bc50226743a0f305aac6ae290259930b6167ccd35f`.
Contact the maintainers for the original console logs by checksum.

<a id="stopped-attempts"></a>

### Stopped attempts

The first binary failed while seeding both schemas because the synthetic
reservation and deferral rows omitted their node and the end transition
needed its lifecycle actor. No timing sample was collected. The raw log
has SHA-256
`d4ce86cb0308cc83a972eb6bb1b72471241829c72c24a8de94c3b09367c442aa`.

With the fixture envelopes fixed at `6de5df1a`, PostgreSQL completed all
53 samples. SQLite completed the baseline warm-up, then stalled trying to
exclude ended Teams in the next warm-up. The stopped run had exit 143 after
133 seconds, with host one-minute load of 24.83 at entry and 20.87 at exit.
A SQLite query-plan probe on the failed fixture showed a correlated scalar
subquery using the per-Team index for each candidate Event. The replacement
materializes distinct candidate Team IDs and checks whether they ended
before streaming their Events. Both backends were rerun together after
that change. The stopped console log has SHA-256
`7369faa80aeb610f19429fe57609429382acd2371be2537a8cdda4b864eea233`.

## Decision

Exclude ended Teams before replay and produce the directory and seat
placements from one active history scan in Member Execute. Keep Worker
credential checks, the proof confirmation, application authorization and
paging. The directory does not decode ended Team rows, so verification of
unrelated ended history belongs to explicit history reads. There are no
schema or RPC changes.

## Revisit conditions

Rerun both backends on the same history mix and Storage entry points if
seat validation starts reading another copy of the active histories, if
ended history reaches the decoder again, or if the Prepare predicate
moves back to the Event-row loop. Require the same authority and output
checks and compare changes against a new A/A run.

## Verification and cleanup

The Storage library tests passed (73 passed, 40 ignored). The PostgreSQL
directory and enrolled-occupancy contracts passed separately. The Server
directory-filtered tests passed (10 passed, one ignored), including
foreign-owner paging and stale-proof and cursor rejection. Clippy passed
for Storage and Server libraries and tests with warnings denied. The
full workspace check was not run.

The PostgreSQL container, its volume and the dedicated VM were removed.
The disposable SQLite files and the worktree build target were removed
after preserving and checking the originals. The shared slot was
released after each attempted run.
