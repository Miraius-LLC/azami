+++
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Count Event rows returned during seat discovery"
status = "In progress"
reason = "Compare full replay with Node and pane candidate selection on the same synthetic Ledger."
+++

# Seat discovery Event rows

## Preregistration

Compare the unscoped history query against candidate selection by Node and
pane. Each candidate goes through the same Event decoder, seating-envelope
validation and Formation replay. Use the exact same Ledger and binding
within each pair. One sample covers the awaited history query through replay
and seat collection. The primary metric is the number of Event rows returned
to storage and replayed. Elapsed wall time in microseconds is secondary.
The database may still inspect Event rows to identify seating Events.

The fixture has 70,000 Events in 88 Teams. Of those, 64 are ended Teams
with 1,090 synthetic Message-recorded Events each. Two current Teams use
the queried binding. Twenty-two active Teams and all ended Teams use a
different pane on the same Node. The fixture creates valid Team starts
and seats with the storage fixtures, appends stateless Message Events,
then ends the older Teams through the Ledger writer. There are no
production inputs. The expected result is two seats from four returned
Events after candidate selection, compared with 70,000 returned Events
before it. Both methods must agree on every seat and its order. Separate
contract tests cover historical placements, sessions, Team selections,
ended Teams, and corrupt Event envelopes.

For each backend and source generation, warm each query once. Measure
five A/A pairs of the original query, then ten alternating A/B pairs.
Stop on any result, row count, or schema mismatch. Preserve all complete
observations and log failed attempts. Time is descriptive unless the
paired change exceeds observed A/A variation. Run both backends on the
same Linux development runner with exclusive heavy-check admission,
disposable PostgreSQL 19 and a temporary SQLite file. Record host load
and toolchain conditions. No migrations or indexes are added.

Entry point: `packages/storage/src/ledger.rs` (`read_discovery_seats`).
Candidate query: `packages/storage/src/ledger/enrolled_seats.rs`
(`visit_binding_histories`). Fixture and comparison: the ignored
`discovery_rows_trial` tests in
`packages/storage/src/ledger/member_discovery_tests.rs`.

## Conditions

Development baseline is `b749b062`. The deployment backport starts at
`793d4c83`. Both comparisons run the original and candidate query paths
compiled into each generation's test binary.

DiscoverMemberSeats uses a read snapshot. Shared Formation Prepare and
Execute use either a snapshot or the existing writer fence according to
the route. Message preparation, admitted Task and seating operations,
continuation commit, and explicit same-pane reconnect can locate seats
under the writer fence. Team Directory's subsequent enumeration of all
Teams remains a separate read.

## Results

Pending.

## Decision

Pending. The targeted lookup must retain strict validation of candidate
histories and explicit Team scopes. The existing full directory replay
and explicit history reads remain available for validating unrelated
histories.

## Revisit conditions

Repeat the same comparisons if the seating Event codec changes, if the
production workload has many histories on the same Node and pane, or
if database scan time remains significant after reducing the work
returned to the application.
