+++
[[trials]]
date = "2026-12-31"
topic = "server"
trial_kind = "diagnosis"
title = "Measure the Task recovery cursor after observations return"
status = "Adopted"
reason = "Both layouts resume four offers at the observation wake with four registration-page SELECTs on SQLite and PostgreSQL 19."
+++

# Task recovery cursor after observations return

## Preregistration

Test whether completing one readiness check can advance the cursor past
other Tasks in the same registration page. Examine the effect of
continuing from the selected registration and using a known pending
registration as the start of a scan. Compare the deployed Server
`0928495f2`, the integration baseline `549c7a4c9`, the candidate with
same-page continuation alone, and the candidate with both changes.

Seed 4,762 cancelled Task Delivery registrations for one Worker in groups
of up to 32 per Team. Create four Tasks using the Server command path.
Each has its own seated window on the same Worker. Hold back the matching
observations until all four have deferred before the first offer. In the
adjacent layout, place all four after the historical registrations. In the
split layout, place 31 completed registrations between the second and
third Tasks. Restore the four matching observations in one report on the
same connection.

Use the deferred scanner and simulate an immediate Ready response to
each read-only recovery check. Count registration-page SELECTs from the
observation report to each ordinary fenced offer. Advance the controlled
clock after an idle scan. Use one logical second per idle scan, with a
second run at 500 milliseconds to model an extra observation wake per
second. Record wall time separately. Also count registration-page
SELECTs on three scans with no outstanding waits. The timing ends when
the deferred scanner returns a fenced offer. The regression tests
exercise the subscription and handoff Receipt separately.

Run each layout once per code variant and backend, serially on the
shared macOS development host with a new test Ledger per trial. SQLite
runs locally. PostgreSQL 19 runs in a disposable local service. Compare
logical ticks and page counts as deterministic outcomes. Treat wall times
as descriptive. A setup failure or an incomplete set of four offers
invalidates the sample. The two fixes together should make all four
offers with the clock fixed and at most five registration-page SELECTs.

## Conditions

The Server entry point is
`apps/server/src/workers/registry/recovery.rs` (`next_deferred_offer`).
The page query is
`packages/storage/src/ledger/recovery.rs` (`deferred_delivery_candidates`).
The Server fixture is
`apps/server/src/workers/team_directory_tests/delivery_recovery.rs`.

The SQLite executables had these SHA-256 digests.

| Variant | SHA-256 |
| --- | --- |
| Deployed | `5d14e91c384107b4c088dc133cfd25516e3a09effa20b18f03a79d2c952d7f52` |
| Integration baseline | `5b554e6022a2fd529a31c0fdbb0e28fc4a2611fbea4d53549bdbe2bfb081f0b6` |
| Continue after the selected registration | `73277fda3b16c882052aa60975d38fa1c6315a486c9de80a82c4fc968290008f` |
| Seek to the waiting registration and continue | `ff6344ca7036fa7a963eed10c9a3cc424633ae76988bf68b857ab5b4fbfd4ce9` |

Run the fixture against the locked test profile:

```sh
AZAMI_FULL_RECOVERY_CURSOR_TRIAL=1 cargo test --locked -p azami-server \
  --lib -- --exact --nocapture \
  workers::team_directory_tests::delivery_recovery::deferred_observations_do_not_wrap_the_completed_registration_history
```

Set `AZAMI_RECOVERY_CURSOR_EXTRA_WAKE=1` for the faster modeled cadence.
For the split layout set `AZAMI_SPLIT_RECOVERY_CURSOR_PAGES=1`. For
PostgreSQL use a disposable database, the fixture with the `postgres_`
prefix, and `--ignored`. Apply only the test instrumentation to the
baselines.

## Results

The deployed build and the integration baseline produced identical scan
counts and logical times. The continuation-only comparison used
`5b847445f`, which carries the same recovery code as `e70963d48`. The
seek-and-continue candidate is `6cd43adda`.

One sample per revision, backend, layout and cadence, plus a repeat of
the deployed adjacent SQLite sample with the same executable. Its four
logical times, page counts, and exit status were identical. Its wall
time to the last offer was 467 ms, compared with 604 ms in the first
sample. At one logical second per idle scan, both backends produced
these counts.

| Variant | Adjacent fourth offer (logical s / page SELECTs) | Split fourth offer (logical s / page SELECTs) |
| --- | ---: | ---: |
| Deployed | 746 / 751 | 444 / 449 |
| Integration baseline | 746 / 751 | 444 / 449 |
| Continue after the selected registration | 147 / 151 | 146 / 150 |
| Seek to the waiting registration and continue | 0 / 4 | 0 / 4 |

In the adjacent deployed layout, the four offers appeared at 296, 446,
596 and 746 logical seconds. At the modeled 500 ms cadence they appeared
at 148.5, 223.5, 298.5 and 373.5 seconds, with 151 page SELECTs between
successive offers. In the split deployed layout the first and third
Tasks appeared together, then the second and fourth appeared after
another sweep. The first offer in the incident depends on the cursor
position and when the Worker next reports observations.

The continuation-only arm put all four offers at the same logical time
after the first discovery. With both changes the four offers each
required one page SELECT and zero clock increments, in registration
order. The same result held after adding the capacity-wake fix
(`d4d7100aa`) to the integration candidate. All variants used three SELECTs
on three scans with no outstanding waits.

At the one-second cadence, the wall time to the fourth adjacent offer
was 604 ms on the deployed build and 12 ms on the candidate with SQLite.
On PostgreSQL 19 it was 4,024 ms and 76 ms. These times describe the
synthetic scans and immediate readiness replies on the shared host.
The count and ordering differences do not depend on host speed. Host
load, driver and database service affect elapsed wall time.

The [offer journal](fixtures/observation-recovery-cursor/offers.tsv)
has SHA-256
`285117e926c88bb76b1aa49d9fe07d8a72764cd745728d119843dc62496d1785`.
The client was arm64 macOS 27.3 on Apple M1 Max. The locked Rust 1.101.0
debug test profile ran in the shared verification slot. PostgreSQL used an
isolated local Linux guest and SCRAM on loopback. Other host activity
was uncontrolled.


The first two attempts stopped during fixture creation. The synthetic
cancellations lacked lifecycle actor attribution. The fixture now writes
those events with the same Operator attribution as a real cancellation.
This setup failure yielded no recovery observations.

### Stale and changing observations

The review reproduced a two-tick delay when the first recorded Task
was cancelled and 64 finished registrations separated it from the
three live Tasks. With the first observation repeatedly appearing and
disappearing before each scan, the earlier cursor interrupted 80
simulated scans without offering any of the three later Tasks.

The follow-up (`0ddf182d5`) processes the known positions in batches.
Both scenarios now offer the three later Tasks at zero logical ticks
with four page SELECTs, including the earlier position. With 4,762
completed registrations, the follow-up still offers all four Tasks
with four SELECTs and zero ticks in both layouts and both backends.
The ordinary and capacity scans retain their own positions.

## Decision

Adopt the cursor changes for known waits. Keep the registration-page
query and the existing fallback scan for waits that the current
connection has not found.

The earlier [terminal page filtering trial](../storage/delivery-terminal-page-cost.md)
records the PostgreSQL and Team isolation costs of changing the SQL page
filter.

## Revisit conditions

Run both registration layouts on both backends. Collect all four offers,
their page SELECTs and logical ticks and preserve the source and raw
outputs. Apply the same acceptance threshold to the final candidate.

## Cleanup

Each SQLite fixture closed its disposable Ledger. The PostgreSQL
runs finished with their container, instance, and disk removed.
Dedicated build targets were retained for repeat verification during
review.
