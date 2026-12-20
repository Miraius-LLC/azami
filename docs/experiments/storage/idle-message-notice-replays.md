+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Count Team replays while Message notices remain pending"
status = "Adopted"
reason = "On both backends, one cold replay served 60 idle notice scans or two idle sweeps with the same pending result."
revisit_when = "Repeat if a change to notice eligibility or stored Event ordering adds a history read to the unchanged path."

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Capture conditions for Message notice replay samples"
status = "Stopped"
reason = "Localized CPU headers interrupted the first queued run before samples."
revisit_when = "Keep environment capture independent of localized CPU headings and repeat the same 60-call replay fixture."
anchor = "stopped-environment-capture"
+++

# Count Team replays while Message notices remain pending

The measured notice-fact reuse candidate is outside develop. The integrated re-offer polling change is documented separately.

Paired A/A time spread and end-to-end latency: Not measured. The structural counts concern the exact fixture.

## Preregistration

Compare baseline `4a6c4a9f` with the scoped notice-fact reuse change on
SQLite and PostgreSQL. Run the existing storage entry points
`scan_message_notice_candidates` and `sweep_messages` against one
disposable Team with a pending notice and approximately 6,300 Events.
Build both revisions with the same test fixture and history counters,
on the same Linux development host with independent Cargo targets.
Record the toolchain, source and binary identities and file systems.

A sample is one simulated minute: 60 discovery calls at the configured
one-second cadence, or two cleanup calls at the configured 30-second
cadence. Call the operations sequentially without sleeping. Use a
fresh Storage instance for each path so the minute includes its cold
read. Record one pair per backend and path. Count the actual
history queries, Team replays and Event rows returned. The fixture
checks that the same notice remains pending and no Event is appended.
The number of calls and the resulting counts are deterministic. This
trial does not compare elapsed time, database rows inspected, or
production throughput.

Keep the existing database-clock deadline, retry time, generation
and observation gates. Check Node registration on the current
transaction and refresh notice facts when the committed Team sequence
changes. Reservation must still validate the current seat and
delivery under the writer. Adopt only if the baseline replays once
per scheduled call, the candidate replays only on the first scheduled
call, and the correctness fixtures pass. Stop on a mismatch and keep
the logs.

## Conditions

The baseline uses `4a6c4a9f` with the preregistration and trial fixture.
The baseline fixture patch has SHA-256
`d28d5bf5f478ad2af70c216e6cd359d973b414d70bca58186f46dca08a6e6eff`.
The candidate is `cb6d9a8131ec82f2779da57a055a9675e26fb53c`.
Both were built with `cargo test --locked --offline -p azami-storage
--lib --no-run` with incremental compilation disabled. The baseline
and candidate test binary SHA-256 values are
`8e4fc90bf11f76a2b11a10b98a7b1647b898f772522d7b8d406603380b6bebce`
and `b183a7fed29295883b17dd46cf87a8b687ca1ca33336df1d0201f8bf5a946b77`.

The runner was a Linux 7.3.6 x86-64 KVM guest with a Ryzen 9 9955HX,
32 visible CPUs (0–31), Rust and Cargo 1.100.1, PostgreSQL 19.0 on
ext4, and a SQLite file on tmpfs. The one-minute load average was
4.25 at the start. Both revisions ran sequentially in the same shared
queue slot. Other host work was uncontrolled.

Use `AZAMI_NOTICE_EXPECTED_REPLAYS=baseline` or `candidate` and run
the built test binary with `--ignored --exact
ledger::messages::tests::sqlite_idle_message_notice_replays --nocapture`
or the corresponding `postgres_idle_message_notice_replays` name.
The PostgreSQL test expects `AZAMI_TEST_POSTGRES_DISPOSABLE=1` and
`AZAMI_TEST_POSTGRES_URL` pointing to a fresh dedicated database.
The fixture creates one named Team, two seats, one pending Message
notice, and enough stateless Message Events to reach exactly 6,300
Events. Each path opens a fresh Storage instance on that database.

The entry points are
`packages/storage/src/ledger/message_notices.rs:868` and
`packages/storage/src/ledger/message_notices.rs:719`. The fixture is
`packages/storage/src/ledger/messages/tests.rs:4347`.
<a id="stopped-environment-capture"></a>

The first queue attempt stopped during environment logging because
the CPU information used localized headers. It produced no samples.

## Results (2026-12-20)

Both backends completed one paired, simulated minute per path. In
these paths, a counted full history statement corresponds to one
Team replay. The counters observed the Event rows actually returned
to storage. Each fixture preserved the same pending notice and
unchanged Event history.

| Backend | Path | Scheduled calls | Baseline replays / rows | Candidate replays / rows |
| --- | --- | ---: | ---: | ---: |
| SQLite | Notice discovery | 60 | 60 / 378,000 | 1 / 6,300 |
| SQLite | Sweep | 2 | 2 / 12,600 | 1 / 6,300 |
| PostgreSQL | Notice discovery | 60 | 60 / 378,000 | 1 / 6,300 |
| PostgreSQL | Sweep | 2 | 2 / 12,600 | 1 / 6,300 |

All candidate history reads occurred on the first call of the
respective path. The counts do not depend on the runner speed. No
elapsed time, query-plan cost or production throughput was measured.

## Decision

Use a bounded cache of body-free notice facts, scoped to the open
Storage instance and keyed by Delivery, Team and committed Team
sequence. A scan also matches the Worker generation before using
cached offer facts. Each pass reads the pending rows and uses the
database clock. Discovery checks Node registration before returning
offers. The writer checks the retry time at reservation, so a notice
that becomes due after discovery can still be reserved in that pass. Sweep
still checks registration before keeping an eligible notice. The
existing writer-side reservation and live observation checks remain
the authority for dispatch.

This reuses facts about an append-only history. A changed committed
sequence triggers the existing decode and replay path. Generation
changes can also require a replay for discovery. Open a new Storage
instance after replacing or restoring a Ledger. Unreadable histories
are still handled by the existing error paths.

The SQLite Storage suite passed 73 tests (38 ignored). The PostgreSQL
Message and continuation contracts passed. The Message contract
checks warm discovery, deadline changes with the same Team sequence,
refresh after a new Event, and Node revocation followed by sweep.
The four count fixtures and Storage Clippy passed. The production
patch three-way applies to `0dc1bf14`; that revision was checked for
patch applicability only. Full workspace verification was outside
this trial.

The restricted originals contain the runner and test logs, baseline
fixture patch, executable fingerprints, and cleanup inventory. Ask a
maintainer for access using the artifact manifest SHA-256
`08f9650df684f8504127ea37b13ee2b3542cebabc9bdccdbd1030b5047939437`.
The original evidence was verified before deleting both build targets,
the disposable database directories, and the baseline checkout.
