+++
date = "2027-01-01"
topic = "worker"
trial_kind = "latency"
title = "Settle an abandoned Claude restart once"
status = "Adopted"
reason = "An abandoned replacement sends one Unseated report instead of two. On PostgreSQL 19 the paired median saving was 2.512 ms. SQLite stayed within its A/A variation."
+++

# Settle an abandoned Claude restart once

## Preregistration

When a claimed Claude Code restart could not seat its replacement,
`supervise_launched_claude` (`apps/azami/src/managed_claude.rs:777`)
reported `Unseated` as soon as startup failed, then reported it again
after the replacement exited. Each report opens a Ledger write. The
candidate remembers the first report and skips the second. If the
replacement exits before startup settles, the report after exit is still
the only one.

Each sample times one abandoned restart after one warm-up, using a fresh
process, a real Ledger, and a peer that settles each report through
`finish_managed_restart_unseated`. Collect 25 A/A and 25 A/B pairs per
database, alternating the order in each pair. Adopt if reports and Ledger
writers fall from two to one when startup fails first and stay at one
when the replacement exits first, and the PostgreSQL median paired saving
is positive and exceeds the absolute A/A median difference. Report SQLite
timing either way. Keep failed samples and stop on the first one. The p95
of 25 samples is descriptive.

## Conditions

The baseline is `549804fd2` with the supervision moved into a testable
function. The candidate is the commit that adds this record. Both are
debug Rust test binaries (rustc 1.101.0), run one at a time on a shared
Apple M1 Max with macOS 27.3. The one-minute load was 8.86 at the start
and 8.26 at the end. SQLite used a local file. PostgreSQL 19.0 ran in a
disposable ARM64 guest with two CPUs and 3 GiB of RAM. Per-core use was
not recorded. The binary SHA-256 values were
`4892ade7181b7e582c66c2c8a62b896d2848c70828384d81194e0e2615f1ba77` (baseline) and
`78f01e4e2f9c0d695212da553b9b3f7345367e0ca5fc72b9f5f51bbdb346d215` (candidate).

The timed [probe](fixtures/abandoned-claude-restart/probe.patch) applies
to the candidate. The count check stays in the test suite:

```sh
cargo test --locked -p azami --bin azami abandoned_restart_settles_once_in_the_ledger
```

Add `-- --ignored` and the [disposable PostgreSQL
setup](../../development.md#continuous-integration) for PostgreSQL.

## Results

Two earlier attempts stopped on their first sample without a timing. The
fixture reused one Worker credential, then one Command ID, when a second
process opened the same database. Each fixture now uses its own values.
The completed run has 200 samples and no failures. Times are milliseconds.

| Database | Cohort | First arm p50 / p95 | Second arm p50 / p95 | Paired saving p50 | Pairs faster |
| --- | --- | ---: | ---: | ---: | ---: |
| SQLite | A/A | 1.907 / 4.539 | 2.194 / 3.873 | -0.146 | 8 of 25 |
| SQLite | A/B | 1.938 / 4.596 | 1.796 / 4.560 | 0.078 | 16 of 25 |
| PostgreSQL 19 | A/A | 6.206 / 9.529 | 6.114 / 7.703 | 0.243 | 13 of 25 |
| PostgreSQL 19 | A/B | 6.206 / 9.055 | 3.675 / 4.426 | 2.512 | 25 of 25 |

Every baseline sample made two reports and two Ledger writes. Every
candidate sample made one of each. Before the change, the count check
failed on both databases:

```text
Unseated (reports, Ledger writers) when establish_finishes_first=true
  left: (2, 2)
 right: (1, 1)
```

[Raw samples](fixtures/abandoned-claude-restart/samples.tsv) SHA-256
`9adbc8cfe3b53082ae6a748854822c6703574b3c5845a26325ea60a7b19cc893`.

## Decision

Adopt the single report. The removed report repeated a settlement that
was already recorded and took the Ledger writer again. The count does not
depend on the machine. The times do, and they exclude the Worker relay,
Server RPC, and network. The data do not show a SQLite saving.

An interrupted report closes its local connection, so the report after
exit still cannot send a second copy.

## Revisit conditions

Repeat if the launcher gains another path that reports an abandoned
replacement, or if the relay starts retrying `Unseated`.
