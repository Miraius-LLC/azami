+++
date = "2026-12-30"
topic = "storage"
trial_kind = "latency"
title = "Limit enrolled Team reads to selected histories"
status = "Adopted"
reason = "Summary p95 fell from 511.709 to 1.286 ms on SQLite and 380.440 to 4.872 ms on PostgreSQL 19. Both backends replayed only the selected Team in the contract test."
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
