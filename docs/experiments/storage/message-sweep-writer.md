+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "latency"
title = "Separate Message expiry from notice history replay"
status = "Adopted"
reason = "Expiry committed before blocked history replay, and a competing writer entered in both candidate runs."
anchor = "results"
+++

# Message sweep writer isolation

## Preregistration

Compare the existing Message sweep with separate expiry and notice
reconciliation. Use a disposable PostgreSQL 19 Ledger with three Teams
of 6,300 Events each, one live notice per Team, and one expired Message.
Block reads of the Event table with a PostgreSQL table lock. Wait for
the reported lock waiter before trying an independent Ledger writer.
Keep the table lock until the writer has entered and verified the
expired body was removed. Bound that independent writer attempt at one
second. Use one baseline and one candidate cold sample on independent
databases, followed by a warm sweep on the candidate. Record the writer
outcome and elapsed time and count Event rows decoded. Use this as a
controlled isolation test, with no percentile or production-latency claim.
Confirm the SQLite rollback regression independently. After the first
matched pair, repeat the baseline and the final implementation in fresh
databases, serially on the same hosts and with the same fixture.

## Conditions

Baseline `66306ea2`. The first candidate was the local two-phase change
before removing an unused helper. The final candidate was `5f7d6337`.
Rust 1.100.1 debug test binaries ran on a native Apple M5 Pro development
machine using the shared check queue and no CPU pinning. A separate
Linux x86-64 development machine ran PostgreSQL 19.0 in a disposable
cluster reached through an SSH loopback forward. Other background load was
present. Every cold run used a fresh database in the same cluster.

The test entry point was:

```sh
cargo test --locked -p azami-storage --lib \
  postgres_message_sweep_does_not_hold_the_writer_while_history_is_blocked \
  -- --ignored --nocapture
```

The fixture uses generated Message Events, not live Ledger rows. It
counts only decoded Team Events. The elapsed metric is the competing
writer acquisition, not the duration of the sweep's own writer section.

## Results

| Sample | Competing writer elapsed | Entered before the history lock was released | Cold history reads | Warm history reads | Test exit |
| --- | ---: | --- | --- | --- | ---: |
| Baseline A1 | 1,003.266 ms | No, timed out | Interrupted | Not reached | 101 |
| Baseline A2 | 1,003.373 ms | No, timed out | Interrupted | Not reached | 101 |
| Initial candidate B1 | 2.304 ms | Yes | 3 replays, 18,900 Events | 0 Events | 0 |
| Final candidate B2 | 2.084 ms | Yes | 3 replays, 18,900 Events | 0 Events | 0 |

The baseline timeout overshoot spread was 0.107 ms. The two candidate
acquisition observations differed by 0.220 ms. The isolation outcome held
in both A/B pairs. The candidate replayed all 18,900 cold Events outside
the writer. Both candidates proved that the expired body had already been
removed before releasing the history lock. Separately, the SQLite
regression observed a retained body and pending notice on baseline when
history replay failed. The candidate committed expiry before propagating
the same error.

The rows above retain the relevant original output. SHA-256 of the full
local test logs, including the expected baseline failures:

| Sample | Log basename | SHA-256 |
| --- | --- | --- |
| A1 | pg-baseline.log | `3d711992a4b376c5cddec7c2490c34228dc63a6d4ca7cd8b19fa2c8ad85509c6` |
| A2 | pg-baseline-repeat.log | `405044d51f455ea5e53dd5322acf1776ee4af82c9698b90c5c0cc4e77c69d70a` |
| B1 | pg-candidate.log | `3ec5a82f9de723f106a44e09b7ffbfac268076baea1315a55ed58478db088ea9` |
| B2 | pg-candidate-final.log | `f58ef343681f905b3219c1013a8c90fa746c053d8fe8832c4099512cbc66bf21` |

## Decision

Adopt the independent expiry commit in
`packages/storage/src/ledger/messages.rs:1643` and the bounded read-and-apply
pass in `packages/storage/src/ledger/message_notices.rs:772`. The write
path reads zero history Events and verifies at most one sequence per
planned notice. A read page returns at most 16 notices. Expiry processes
at most 128 rows of each kind per turn, including each of the two notice
tables. The custody of the writer lock during replay follows the
transaction structure. The sampled elapsed times depend on machine,
transport and load. Production timing after deployment was not measured.

`packages/storage/src/ledger.rs:1986` uses a watermark and only selects Teams
with matching Delivery Events for the Node. For each selected Team,
`scan_delivery_history` still reads the entire history through the
watermark before filtering for new deliveries.

## Whole-pass follow-up

The scheduled sweep applies successive 16-notice pages within its
existing two-second deadline and stops at the end of a pass. It records
the last completed page and retries any interrupted page. An invalid or
unsupported Team history is skipped, preserving other decisions on the
page. The SQLite capacity fixture seeded three Teams with eight notices
each and verified that a new notice could be registered for the last
Team after its Member moved. The sweep used one expiry transaction and
two reconciliation transactions.

The PostgreSQL test shares the disposable test database via an isolated
schema and locks only the schema-qualified fixture table. The same cold
and warm Event counts held in the follow-up. It also blocks the second
write page, verifies that exactly 16 changes survive the two-second
timeout, and checks that the next sweep continues past the committed
page before the pass wraps.

## Revisit conditions

Recheck cold replay row counts with the same three-Team fixture when
incremental Team history becomes available. Recheck the scheduled pass
under representative contention if deployment still records slow Message
cleanup writer holds.
