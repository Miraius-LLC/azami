+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Verify active Team directory reads on the retained Ledger"
status = "Adopted"
reason = "SQLite and PostgreSQL both return 95,793 Event rows instead of 136,399, with the same active placements and visible Team IDs."
anchor = "results"
+++

# Active Team directory on the retained Ledger

The original active-directory change is in develop; the measured retained-Ledger port is outside develop.

Target: the retained-Ledger directory at `packages/storage/src/ledger.rs:4846` in the tested port.

## Preregistration

Verify the active directory backport from `d60720b8` on the retained
Ledger at `8e558630`. Compare the number of Event rows delivered to the
Storage decoder for Member Prepare and Execute. Adopt the port if both
SQLite and PostgreSQL return fewer rows, the active placements and
visible Team IDs match, and the existing directory contract tests pass.
Rows scanned inside the database, latency, and RPC overhead are outside
the measurement.

Use the same synthetic 29-Team, 71,091-Event fixture on each backend.
Compare one baseline and one candidate observation per backend. The
baseline uses the ordering and history scope of the old Prepare and
Execute, including the per-Team history loop in Execute. The candidate
calls the production Storage methods. The fixture's assertion checks the
counts against the seeded histories. Row counts are deterministic for
this fixture, so repeated timing samples and an A/A timing comparison
are unnecessary.

Run the two arms sequentially in one shared check slot with
`cargo test --locked -p azami-storage --lib directory_trial -- --ignored
--nocapture --test-threads=1`. Use disposable PostgreSQL 19 and a
temporary SQLite file. A failed setup, output comparison or row-count
assertion invalidates that observation.

## Conditions

The tested candidate source is recorded in
`78643f8314e8613d1011704255c0e3b3fffecd63`.
The trial ran on x86-64 Linux on a 32-logical-CPU Ryzen 9 9955HX machine
with Rust and Cargo 1.100.1. The test build was unoptimized with debug
information disabled and four build jobs. SQLite used a disposable
RAM-backed file. PostgreSQL 19.0 ran as a disposable local server over a
private Unix socket. The tests ran sequentially in one shared slot with
another slot available to other jobs. The one-minute load was 16.72 at
entry and 10.56 at completion. CPU affinity was unrestricted.

The first attempt exited before collecting rows when the client-only
PostgreSQL tools could not find a server executable. The retry used a
complete PostgreSQL 19.0 installation and a fresh cluster.

The retained release uses its existing Worker pairing APIs for the
fixture. The baseline test arm reproduces the old history scope and
order on the same seeded data as the candidate. The distinct candidate
Team selector preserves the set of binding candidates with ended
filtering disabled.

<a id="results"></a>

## Results

Both SQLite and PostgreSQL 19 returned identical active placements and
visible Team IDs in the two arms. The Storage directory and discovery
contracts and CLI seated-list tests passed on both backends. The Server
directory tests passed, including cursor handling and stale proof rejection.

| Arm | Prepare Event rows | Execute Event rows | Total |
| --- | ---: | ---: | ---: |
| Retained baseline | 32,654 | 103,745 | 136,399 |
| Active filtering and shared Execute replay | 30,780 | 65,013 | 95,793 |

The [raw row counts](active-team-directory-retained-ledger.tsv) preserve
the backend, arm and count output. Their SHA-256 is
`e745cded664138f5ab6cf7974aef7c8d16f084aca5f536943004d3b011a89c48`.
The counts are independent of timing variation for this fixed fixture.
Other Ledger distributions may differ.

## Decision

Adopt the port for the retained Ledger. In the fixture it saves 40,606
decoded Event rows per Member directory request on either backend.

## Revisit conditions

Recheck both row counts and the directory contracts if a future change
alters which histories authorize the directory or which Team states
appear in it.
