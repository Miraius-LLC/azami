+++
date = "2026-12-31"
topic = "storage"
trial_kind = "latency"
title = "Skip settled admissions during the first input expiry sweep"
status = "Adopted"
reason = "Settled admissions no longer reopen Team history. The first sweep met its budget at about 82,000 Events but exceeded it after doubling one active Team history."
+++

# Skip settled admissions during the first input expiry sweep

Repeated maintenance deadline warnings after Server replacement led to
the first expiry sweep. Its cursor starts at zero and the old scan
returned each historical admission, including admissions with a durable
outcome. The Server reopened Team history for each candidate, even when
it took the reader-only return path described in [the writer gate
trial](input-expiry-writer-gate.md).

## Fixture and criterion

Start from `a459b6d304a88f188f1dabaeb5c6719072fd325a`. Use the linked
Server regression fixture on isolated SQLite and PostgreSQL 19. The
fixture builds 64 historical settlements through the existing write
APIs and expands one by 16,384 copies, preserving all five Events and
their relative sequence and substituting distinct Delivery identities.
The same Team also has an earlier v1 abandonment, a Receipt, a proven
non-submission, and one unresolved expired admission. Start with a new
Storage connection and empty application caches. Time the first call
to the actual sweep under the production two-second timeout. Passing
requires that call to reach the unresolved admission and that later
competing sweeps settle it exactly once. A late Receipt must still be
accepted. The existing writer and lease checks must still apply.

The baseline used the regression fixture with the original discovery
query. One baseline and one candidate sample per engine were run serially.
Each used a fresh database. There was no OS cache flush, randomization,
or statistical latency estimate. The timed range excludes fixture
creation, the artificial advancement of the lease used by the
correctness controls, and later sweeps.

```sh
AZAMI_TEST_LARGE_INPUT_EXPIRY_HISTORY=1 cargo test --locked -p azami-server \
  --lib sqlite_automatic_input_expiry_replays_both_event_versions_once -- --nocapture
AZAMI_TEST_LARGE_INPUT_EXPIRY_HISTORY=1 cargo test --locked -p azami-server \
  --lib postgres_automatic_input_expiry_replays_both_event_versions_once -- --ignored --nocapture
```

Use the [disposable PostgreSQL setup](../../development.md#continuous-integration)
for the second command. The measurements used debug Rust binaries
(rustc 1.101.0) on a shared Apple M1 Max running macOS 27.3. PostgreSQL
19.0 ran in a disposable ARM64 guest with two CPUs and 3 GiB of RAM.
The PostgreSQL 19 client-only installation could not launch a server.
That attempt ran zero tests and was replaced with the guest.

## Result

| Engine | Baseline | Candidate | Outcome |
| --- | ---: | ---: | --- |
| SQLite | ≥2.001 s (exit 101) | 1.064 s (exit 0) | One abandonment, late Receipt accepted |
| PostgreSQL 19.0 | ≥2.001 s (exit 101) | 1.086 s (exit 0) | One abandonment, late Receipt accepted |

The baseline was cancelled at its maintenance deadline on both
engines, so the elapsed values are lower bounds for completion. An
earlier 1,024-history SQLite trial finished the first pass in 218.9 ms
but still discovered already-settled admissions and failed the candidate
assertion. [Samples](fixtures/input-expiry-startup/samples.tsv).

## Decision

Subtract receipt, confirmed non-submission, and abandonment Events by
Team and Delivery in the scan snapshot. Use the stored Delivery identity
because Receipt Event IDs may contain compact references and older
abandonments can lack a causation ID. A Result does not prove delivery
and stays outside the filter. The first sweep still scans Event keys and
reads the histories of Teams with unresolved admissions. It no longer
reopens history per settled admission. The existing expiry deadline,
monotonic lease confirmation, and writer-side authority check stay in
place. Repeat the trial if cold replay of an active Team dominates the
maintenance budget.

## Cold history growth

The first sweep still scales with the history size of a Team that has
an unresolved admission. The follow-up pinned `4c57bf485` and changed
only the number of already-settled fixture copies, from 16,384 to
32,768 and back to 16,384 (roughly 82,000, 164,000 and 82,000 Events).
Instrument the first `scan_delivery_input_expiries` call and the
following `settle_pending` call separately in the Server sweep. Let
the diagnostic sweep complete past the production deadline to observe
its full cost. Also run the discovery query on another new Storage
connection after the only unresolved admission is settled. A new
Storage connection starts with empty application history caches, but
the database and OS caches were not flushed. The host and isolated
database setup match the first trial.

The doubled history exceeded the two-second production budget on both
backends. In the doubled fixture the first sweep took 2.098 s on SQLite
(163 ms discovery, 1.935 s settlement) and 2.228 s on PostgreSQL 19
(506 ms discovery, 1.719 s settlement). Discovery with zero candidates
still took 166 ms and 499 ms respectively.
[Follow-up samples](fixtures/input-expiry-startup/scaling.tsv).

The first pass attempts settlement only after discovery. With a cold
Team, `expire_delivery_input` reads the entire Team history and
reconstructs its projection before checking the persisted deadline.
An expired admission also goes through the writer-side check, where
the reader's reconstructed history can be reused. The restart lease
is still active on the first pass, so the first settlement stage
does not append an Event. The full commit and late Receipt controls
run later in each sample. The existing read cache can retain a replay
that finishes after its caller times out, allowing a later tick to use
the result. A Ledger-wide Event count does not establish how large the
particular Team to be replayed is.

The discovery SQL itself also grows, even with zero candidates. Its
`EXCEPT` has to match admissions and outcomes before the final
`LIMIT`. Pushing down the limit or restricting discovery to a recent
time range would either change how much history a pass covers or miss
an older unresolved admission. A partial index could narrow the types
read, but still grows with the number of admissions and outcomes and
does not bound replay of a long-lived Team. The existing direct
delivery rows are not a complete index of these Event-backed
admissions and terminal outcomes.

A small follow-up could check whether the persisted deadline and
restart lease can permit a write before opening Team history. That
would move the cold replay out of passes which can only return
Pending. It would leave the replay cost of a real settlement and
would need tests for outcomes arriving during the lease, retained
monotonic lease checks, and the unchanged authority check under the
writer. To make discovery proportional to unresolved work at restart
requires an authoritative unresolved-admission projection maintained
with the existing Event writes. Bounding the cost of a due write
also requires addressing cold Team replay.
