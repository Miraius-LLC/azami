+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Measure Ledger writer contention with eight seated callers"
status = "In progress"
reason = "Attribute writer wait and occupancy before proposing changes."
+++

# Ledger writer contention with eight seated callers

## Preregistration

Measure the current `911a1ed9` paths on disposable PostgreSQL 19.0 and
loopback HTTP. Use a release-profile build of a disposable source archive
and the existing CLI Member/Report fixture with eight distinct verified
panes and seats. Seed one Team to 10,000 Events with Progress metadata
distributed over its eight Tasks. Seed with the existing Event encoder at
the storage seam and verify the resulting Team is readable through normal
CLI commands. Use synthetic bodies only. Product sources in the research
worktree are outside the instrumentation.

Use eight sequential warm-up calls, one per actor. Then run a sequential
comparison and eight overlapping waves with one invocation per actor.
Rotate two Message sends, two Progress submissions, two Message command
lookups and two Team status reads through the seats each wave. Use unique
Command IDs for new writes, and look up each actor's previously recorded
Message by its original Command ID. Require exit 0 and an operation-specific
result. Preserve failures and report which commands had no samples. Do
not use a live native agent or measure Door-to-turn time. The fixture
keeps a connected synthetic Worker and the ordinary periodic Message
sweep enabled.

In the archive, use the application's monotonic clock around PostgreSQL's
advisory lock call and transaction completion. Wait is request-to-grant
acknowledgement for the lock statement. Hold is grant acknowledgement
through commit or rollback acknowledgement. They include client/DB
transit at those boundaries, do not include pool checkout, and estimate
the database's writer interval. Emit only a synthetic invocation label,
RPC, interval values and completion outcome. Record command wall time
separately. Compare summary counts with the existing
[Message count](team-message-sql-counts.md) and
[Round-trip count](postgres-cli-round-trips.md) records. Use the earlier
[credential writer](member-credential-writer-hold.md) work to distinguish
full replay from incremental credential revalidation.

Run the same source and synthetic workload twice, once with numeric lock
events and once without them, in independent fresh databases. Keep the
serial and mixed phases separate. Compare wall-time medians to estimate
probe overhead, and report n, median, p95 and max as descriptive values.
Capture the release test/CLI hashes, fixture digest, host load, output
hashes and cleanup. Compare only measurements at the same boundary.
Use the measurements for prioritization. Adoption of a change requires
a separate comparison that preserves current revocation, placement,
reconciliation, and message privacy behavior.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Use the same eight-seat, 10,000-Event input and lock boundaries when
testing any proposal against this record.
