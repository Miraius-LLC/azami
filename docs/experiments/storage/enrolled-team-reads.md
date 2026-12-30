+++
date = "2026-12-30"
topic = "storage"
trial_kind = "latency"
title = "Limit enrolled Team reads to selected histories"
status = "Adopted"
reason = "Summary p95 fell from 511.709 to 1.286 ms on SQLite and 380.440 to 4.872 ms on PostgreSQL 19. The follow-up kept both foreground replay slots available and brought short-read p95 under Node directory contention from 1389.205 to 12.491 ms on SQLite and 705.605 to 594.416 ms on PostgreSQL 19."
revisit_when = "Repeat the paired same-Node workload if the directory projection or history cache changes, or if concurrent reads approach the replay slot limit."
+++

# Read only the selected enrolled Team history

## Preregistration

Measure the same Worker-authenticated loopback `ReadPickerView` call for
an enrolled Node. The observed calling window has no Team seat. Select one
active Team by exact ID and keep the response, selected history, credential
and observation fixed. Also time the enrolled Node's directory with page
size one. Reuse the 29-Team Event count and lifecycle layout from the
active-directory fixture, with short synthetic Message Events. Apply the
same layout to SQLite and disposable PostgreSQL 19.

Each build uses an independent disposable Ledger for each block.
The order is A1, A2, B1, A3, A4, B2 on each backend. After three warmups,
each block collects twelve paired summary and directory requests. Require
the same summary and first directory page across arms, excluding only
the origin-bound opaque cursor from cross-fixture checks. Verify the full
cursor within every block. The summary must improve p95 by at least
20 ms and more than the baseline A/A variation on both backends. Do not
retain the directory change if it materially regresses.
Keep failed runs and their reason in the record.

## Conditions

Baseline product revision: `7040053034188af3e2a5f4445ca03d5944ce394b`.
Candidate: this change. Both test binaries used the same unoptimized Cargo
test profile and the same synthetic fixture. The fixture starts the real
Server router, verifies a current unseated window, and closes the pool and
socket before dropping its Ledger. No production credentials, Worker, or
agent provider are involved. Timing excludes fixture setup, process
startup, TLS and the CLI. The PostgreSQL fixture uses the loopback port
forward to an arm64, two-vCPU, 3 GiB disposable VM and the
`postgres:19-bookworm` image
`sha256:4883da92f5782327992f60b6ce96c4f20040c73bad8486cf8c40f9ed4c0b578b`.

## Qualification and stopped attempts

The same contract test checks the selected ID, rename, literal/short
reference collisions, a same-named Team in another namespace, a Team
created by another Node, an ended Team, credential revocation, and a
window whose observed session has changed. The cold baseline incorrectly
replayed three Teams and nine Events. Both backends passed with the
candidate, reading only the selected Team's three Events in that case.
The fixture test names are
`sqlite_enrolled_summary_reads_only_the_selected_history` and
`postgres_enrolled_summary_reads_only_the_selected_history`.

The first build stopped on an output-digest formatting error. Another
preflight stopped on the fixture's invalid owner for an enrolled Team.
The first PostgreSQL port forwarding attempt stopped during authentication,
before creating a database. The retry verified the identity of the
disposable cluster on its own explicit port. The unanalysed PostgreSQL
trial then reached its 5 s diagnostic client timeout before a complete
block. The retry analyzes the fresh PostgreSQL fixture, uses the same
20 s diagnostic budget in both arms and renews the test generation
outside timing. No product deadline changes.

## Results

| Backend and entry | n per A/B side | Baseline p50 / p95 / max (ms) | Candidate p50 / p95 / max (ms) |
| --- | ---: | ---: | ---: |
| SQLite summary | 24 | 444.543 / 511.709 / 591.729 | 0.786 / 1.286 / 1.479 |
| SQLite directory | 24 | 443.625 / 513.504 / 555.810 | 1.045 / 1.432 / 1.843 |
| PostgreSQL 19 summary | 24 | 377.235 / 380.440 / 382.896 | 4.253 / 4.872 / 5.686 |
| PostgreSQL 19 directory | 24 | 381.376 / 413.814 / 425.594 | 5.280 / 6.266 / 6.401 |

SQLite baseline A/A largest absolute paired differences were 106.899 ms
for the summary and 101.773 ms for the directory. Each of the six blocks
returned the same decoded summary and normalized first directory page.

PostgreSQL baseline A/A largest absolute paired differences were
46.499 ms and 24.391 ms, respectively. The replanned PostgreSQL series
completed all six blocks with identical outputs. Samples are on one
arm64 macOS host with ten logical CPUs, rustc 1.101.0, and the shared test
slot. The dedicated VM's CPU affinity was not pinned. Each block's
host load, distributions including p99, and per-position differences
are in the archived trial log and [summary table](enrolled-team-reads.tsv).
The test profile, warmed histories and short synthetic input limit
generalization to other machines and production deployments.

## Decision

Use the active Team name and first Event to select candidates within the
existing read snapshot, then read the selected Team through its known
latest Event. The directory uses the same head lookup and committed
history cache. Keep credential checks, the final live-window check and
ambiguous selector behavior on this path. The summary meets the
20 ms and A/A criteria on both databases. The second endpoint also
improves on both. No schema or public command changes are required.

## Foreground reads during cold directories

Review found that the first candidate also reserved a foreground replay
permit for an enrolled Node's directory. With two cold directories in
flight, both permits could stay occupied through every listed Team and
delay a short Member read or a Task wait. The pre-change enrolled
directory did not reserve this permit. The single-Team summary and the
seated directory have separate, existing foreground read paths.

Compare the pre-change revision, the first candidate `bc82e961c`, and
a follow-up whose Node directory reuses the cache without reserving a
foreground replay permit. The same baseline and read snapshot continue
to apply. Only the Node directory changes in the follow-up.

The contention fixture reuses the 29-Team layout above and adds a
separate two-Event Team for the short read. For each race, open a
Storage with an empty committed history cache, bring two directory
calls to a test synchronization point after entering their read
transactions, then release them and start the short Member read. The
timed short read includes permit and connection acquisition, history
validation, and completion of the snapshot. Run the same comparison
with the existing seated directory and also measure warmed Node and
seated directories. This is a storage-level trial. Its times cover a
different interval from the earlier loopback RPC measurements.

Per backend, collect twelve samples in each of two pre-change A/A
blocks, then twelve per block in candidate, follow-up, pre-change,
pre-change, follow-up, candidate order. Require correct outputs, the
foreground regression on both databases, and a short read near the
pre-change distribution during Node directory contention while
retaining the warmed Node directory's benefit. Report the seated
directory as a comparison.

### Foreground contention results

The regression failed on the first candidate on both backends because
the Member read and Task wait did not finish while the two cold Node
directories were paused. Both reads completed while the directories
were still paused after the fix. The fixture and the assertion deadline
were the same in both revisions.

The contention fixture had 30 Teams and 71,171 Events, including the
separate two-Event Team for the short read. The two cold directories ran
on a single Storage instance in each race. Waiting at the test signal was
outside the timed interval. The warm measurements used a retained
Storage after three warmups on each directory path. The same
directory Team IDs and short-read result were verified on every run.
All times below are nearest-rank p95 in milliseconds, with 24 samples
per entry per revision. The warm and cold measurements use the storage
methods, without a Server or terminal provider.

| Backend | Measurement | Pre-change | First candidate | Follow-up |
| --- | --- | ---: | ---: | ---: |
| SQLite | Short read with two cold Node directories | 3.917 | 1389.205 | 12.491 |
| SQLite | Last of the two cold Node directories | 1159.481 | 1387.738 | 1249.442 |
| SQLite | Warm Node directory | 550.299 | 1.673 | 1.595 |
| SQLite | Short read with two cold seated directories | 1408.346 | 1640.920 | 1754.291 |
| SQLite | Last of the two cold seated directories | 1407.130 | 1640.901 | 1753.192 |
| SQLite | Warm seated directory | 34.772 | 35.720 | 38.985 |
| PostgreSQL 19 | Short read with two cold Node directories | 785.825 | 705.605 | 594.416 |
| PostgreSQL 19 | Last of the two cold Node directories | 780.980 | 669.518 | 591.363 |
| PostgreSQL 19 | Warm Node directory | 398.872 | 8.808 | 9.227 |
| PostgreSQL 19 | Short read with two cold seated directories | 757.698 | 815.190 | 838.273 |
| PostgreSQL 19 | Last of the two cold seated directories | 714.166 | 778.269 | 800.756 |
| PostgreSQL 19 | Warm seated directory | 18.497 | 23.144 | 18.737 |

SQLite host one-minute load was 11.58–16.00. The largest absolute baseline A/A difference was 1.799 ms for the contested Member read, 94.113 ms for the warm Node directory, and 182.320 ms for the contested seated comparison.

PostgreSQL 19 host one-minute load was 13.95–25.95. The largest absolute baseline A/A difference was 50.266 ms for the contested Member read, 19.618 ms for the warm Node directory, and 41.464 ms for the contested seated comparison. Both baselines and the follow-up used the same
arm64 macOS host, unoptimized Rust 1.101.0 test profile, and the same
PostgreSQL 19 image and size of disposable VM as the first trial.
Host load was sampled at block boundaries. CPU use and the share of
wall time spent waiting for a permit were not measured separately.
The seated directory keeps its earlier permit behavior. Its short-read
comparison measures the same path in all three builds.

The follow-up retains the warm directory improvement on both backends.
During two cold Node directories, SQLite's short read finishes well
before the pair. On PostgreSQL 19 its end-to-end time still approaches
the pair's completion time. The regression test isolates the foreground
permit from the effects of concurrent database and host work.

The initial archive build stopped at toolchain config trust. The next
attempt exposed benchmark fixture helpers absent from the pre-change
revision. A later build succeeded and stopped at the same config trust
check when collecting the binary. The measured builds use one pinned
toolchain and the same fixture harness in all three revisions. The
regression's first helper refactor overflowed the stack in an existing
delivery-scan test. Restoring that test's original helper made both
regression tests and the existing delivery-scan tests pass on both
backends.

### PostgreSQL interval check

The follow-up's Member read still took more than half as long as the
cold directory pair, so a separate instrumented run timed the stages
of that read. Four fresh races per revision gave these ranges in
milliseconds. These samples are separate from the p95 table.

| Revision | Acquire foreground permit | Open read snapshot | Complete Member read after snapshot opens |
| --- | ---: | ---: | ---: |
| Pre-change | 0.003–0.007 | 732.8–908.6 | 3.3–4.9 |
| First candidate | 515.5–542.7 | 32.2–34.5 | 3.8–4.1 |
| Follow-up | 0.003–0.004 | 522.4–590.0 | 3.2–5.0 |

The follow-up removed the permit wait in all four races. The remaining
time accrued while opening the read snapshot, a stage that includes
obtaining a connection and beginning the PostgreSQL transaction.
This trial does not isolate pool acquisition, connection setup, and
the transaction round trip within that stage.

[Contention summaries and A/A deltas](enrolled-team-reads-contention.tsv).
Summary SHA-256: `770da256ee2ac02d981b3f14aeb4204793207ec12a0d823a047afb9c031f511b`.

## Originals

The A/B sample summary beside this record retains per-block p50, p95,
p99, minimum, maximum and paired deltas. The complete originals and
the disposable benchmark fixture are archived separately. The public
summary and binary digests below identify the run. The harness closed
and dropped the fixture Ledgers after sampling.

Summary SHA-256: `841fc31e72a574a8534080b52510c53f76d6ed21b83fb60f3a4e16bd305a36ee`

| Backend | Baseline test binary SHA-256 | Candidate test binary SHA-256 |
| --- | --- | --- |
| SQLite | `f584e5639a9fa76a85ac8ec52f12849fd0ef92692347ceffaaabb8397cb0a82f` | `f00842efbcf5f6929c06f34253266b45b559f6e17370c0353389da996b7ec4a1` |
| PostgreSQL 19 | `a35262a810bda3ca31be36b384bd1ccc7fde1840133b0cd04b52eb388de55cff` | `3d7b2177bbcb0b476b9fa0fb68dfc0db5fa55ede9d1575cfd786ba6b996ef803` |
