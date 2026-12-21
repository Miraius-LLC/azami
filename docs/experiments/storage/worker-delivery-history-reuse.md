+++
[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed history for Worker deferrals"
anchor = "worker-deferrals"
status = "Adopted"
reason = "The warm deferral decoded zero of 40,000 prior Events and retained eight PostgreSQL exchanges. Every paired latency gain exceeded the largest A/A difference."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed history when a Worker reconnects"
anchor = "worker-reconnect"
status = "Adopted"
reason = "The warm reconnect scan decoded three new Events instead of 80,004 and reduced PostgreSQL exchanges from 13 to five for the same ordered candidates."
+++

# Reuse committed history for Worker delivery

## Preregistration

Use baseline `56e92251` and the existing Storage entry points. Measure a first
deferral under its writer lock and a reconnect scan for a new generation.
Keep the backend, source fixture, warm-cache preparation, input, output
assertions and server settings fixed. Count decoded Event rows with the
existing test counter and database statements from the disposable PostgreSQL
statement log, including BEGIN and COMMIT. Wall time covers the Storage call
only, from transaction entry through its completion. D1 should reduce decoded
rows without adding exchanges. D2 should reduce both decoded rows and SQL
exchanges in the warm multi-Team case, including a history with a newly
committed suffix. A newly opened cache may still need one read per Team.
Preserve deferral identity, fence and rollback, the candidate order and
previous generations, and expiry and filtering behavior.

Use the `worker_delivery_history_trial` tests, with nine Teams and 40,000
and eight 5,000-Event histories, on the shared Linux development host.
PostgreSQL 19 runs on loopback in a disposable cluster. SQLite uses the same
logical fixture for correctness and does not establish a latency claim.
Collect one discarded warm-up per executable and six A/A and six A/B
pairs, sequentially, alternating A/B order. Prepare a fresh fixture per
sample. Outside the timed calls warm the cache, then append a Task from
another Storage instance for the D2 suffix case. Report p50, p95 and p99 as
descriptive for this sample size. Record the A/A spread and pair differences.
Adopt for reduced structural work with identical outcomes and no consistent
latency regression outside A/A. Claim faster wall time only if the paired
gain exceeds the largest A/A difference. Stop on output mismatch or unsafe
fixture state; retain failed and interrupted attempts.

## Conditions

- Baseline product source was `56e92251`. The deferral change is
  `dc2bb362`. The combined candidate was `888a5c27` plus the same
  measurement fixture on both arms. The tracked fixture renames its two
  test entry points to keep the dedicated large trial out of the shared
  PostgreSQL test pool. The data and timed calls are the same.
- Shared Linux x86-64 KVM guest, AMD Ryzen 9 9955HX, logical CPUs 0–31
  available, kernel 7.3.6, Rust 1.100.1, Cargo test profile with line tables
  and PostgreSQL 19.0 on loopback. The shared heavy-check slot serialized the
  runs. One-minute load was 1.78–3.25. Other tenant activity was uncontrolled.
  CPU instructions, RSS, and unlogged production latency were not measured.
- The [fixed fixture](../../../packages/storage/src/ledger/messages/tests/delivery_history_trial.rs)
  fills nine Teams and one fenced Task per Team. It warms each Team's
  cache and commits one additional Task from another Storage instance
  before the reconnect scan. Every sample uses a new database. The deferral
  must record its original ID exactly once and no longer offer that Task.
  The reconnect scan checks the ordered IDs and their original generation.
  Timed entry points are `append_worker_deferral_with_credential` and
  `pending_delivery_reoffers` in
  [ledger.rs](../../../packages/storage/src/ledger.rs).
- Build each arm with `cargo test --locked -p azami-storage --lib --no-run`.
  Run the selected test binary with
  `ledger::messages::tests::delivery_history_trial::worker_delivery_history_trial_postgres --ignored --exact --nocapture`,
  using a fresh disposable database through `AZAMI_TEST_POSTGRES_URL`
  and `AZAMI_TEST_POSTGRES_DISPOSABLE=1`. For a baseline rebuild, apply
  only the fixture module and its declaration to the baseline. Set
  `log_statement=all` on the isolated server and count execute/statement
  lines between the two markers for each call. Exclude the markers
  themselves, setup, and background activity. This counts application SQL
  statements and transaction boundaries, not TCP packets.

## Results

Six A/A and six A/B pairs completed after one baseline warm-up for A/A
and one warm-up per arm for A/B. Latency summaries are milliseconds and
p95/p99 use nearest rank. The tails are descriptive for six observations.
Positive pair differences are the time saved on the candidate.

| Entry point | Decoded Events, A → B | History SELECTs, A → B | SQL exchanges, A → B | A p50 / p95 / p99 (ms) | B p50 / p95 / p99 (ms) | Max A/A absolute difference (ms) | A/B paired saving range (ms) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Deferral | 40,000 → 0 | 1 → 1 | 8 → 8 | 228.86 / 230.96 / 230.96 | 10.42 / 28.14 / 28.14 | 25.03 | 202.82–220.16 |
| Reconnect | 80,004 → 3 | 9 → 1 | 13 → 5 | 447.45 / 472.46 / 472.46 | 18.61 / 21.84 / 21.84 | 29.13 | 414.17–450.62 |

The test binary SHA-256 values were
`a4af0a4c02ac2c8944364206a6451f688b06e22c00a5a8859d7b016da0d4ac23`
and `029a6f35d656acbeb2087d183cd7422c42710f571ab31f86776aa46d7f92ca8c`.
The [sample journal](worker-delivery-history-reuse/samples.tsv)
and [checksums](worker-delivery-history-reuse/SHA256SUMS) include all
completed samples and label warm-ups as pair zero.

The initial baseline launch stopped before sampling because a tool shim
could not read the archive checkout's untrusted mise config. A subsequent
launch stopped in fixture setup because a Task lacked an acceptance
criterion. The first candidate build exposed a second admission-helper
caller using a slice. The final candidate wraps that call in the existing
borrowed history view. None of these attempts produced a timed sample.
The restricted runner and raw output archive SHA-256 is
`8632fb1711067f90aa9b4c5a5473a504a4f6cca3198a52fed3d6e3901353d5fe`.
Authorized readers can request it from the maintainers. The disposable
clusters stopped on success and failure. The scripts, logs and reusable
build target remain in the experiment workspace.

## Decision

### Worker deferrals

**Adopted.** Use the writer's committed prefix and check the same Event
identity, admission, Worker generation, and final connection before commit.
The warm call still checks for a committed suffix once. The cold path may
still need the whole Team. The structural reduction is backend independent
for the matched warm fixture. Wall effects outside these conditions are
undetermined.

### Worker reconnect

**Adopted.** Read the latest sequence of each eligible Team with the
candidate list in one snapshot. An exact cached prefix requires no
history query, and a newly committed suffix needs one bounded query.
Candidate order, the returned watermark, and the reservation's writer-side
checks stay in place. Cold or evicted Teams still require individual
reads. The structural reduction follows the number of stale Teams.
Wall effects outside the matched warm fixture are undetermined.

## Revisit conditions

Reopen if the same fixture decodes more than the committed suffix, if an
unchanged cached Team needs another history SELECT, or if reconnect after
a cold start becomes the dominant path in a representative workload.
Repeat the same SQLite and PG19 correctness checks and use matched
PostgreSQL A/A and A/B samples before claiming a cold-path or an
end-to-end speedup.
