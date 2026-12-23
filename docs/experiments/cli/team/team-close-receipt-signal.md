+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Wake Team close when a notice receipt commits"
status = "Adopted"
reason = "Receipt wakeup reduced prompt-handoff median from 172.042 to 121.632 ms and unconfirmed closure from 152 to 60 median SQL exchanges while retaining the wait."
revisit_when = "Repeat on the deployed transport and with multiple recipients if close latency or receipt load regresses."
+++

# Team close receipt signal

## Preregistration

Compare the polling baseline at `f0ca1c9a` and the receipt-driven candidate
on isolated PostgreSQL 19. Use the same EndRun entry, single-recipient
fixture, direct-capable subscription and five-second wait on both revisions.
Run 20 samples per revision and condition, in alternating blocks of five.
The three conditions are a matching handoff, no handoff, and disconnect
before handoff. The fixture waits 35 ms after receiving the offer before
reporting the matching handoff to allow the initial status check to run.
Record median and nearest-rank p95 for elapsed milliseconds
and database exchanges separately. Check the exact confirmation result
and one End Event. Require fewer status reads without changing which
recipient is confirmed or shortening the maximum handoff wait. Report
timings as descriptive when the sample spread overlaps.

The earlier [Team close experiment](../../server/team-close-notice-wait.md)
compared eligibility with and without a subscription. This trial keeps
the eligibility rule and compares the waiting mechanism.

## Method

Use the real `FormationService/EndRun` HTTP route with an isolated
Operator and one seat. The fixture subscribes before close, verifies
the offer body, and checks the response Roles and exactly one End Event.
Fixture setup and post-close assertions are outside the timing boundary.
The elapsed measurement starts before sending EndRun and ends after
decoding its response. SQLx trace events in the EndRun request span count
completed statements, including transaction controls. The notice lookup
count covers queries for the direct notice status. SQL in the independent
Worker outcome RPC, TCP packets, and wire-level protocol messages are
outside the exchange count.

The first baseline block stopped after nine samples. The test Server
used the same reader registration across the whole block, and the next
observation request returned HTTP 503 after the 30-second reader lease
expired. The comparison starts each three-condition round with a fresh
disposable database and Server. The nine incomplete rows are excluded.

To repeat the comparison, apply the [fixture instrumentation](team-close-receipt-signal-instrument.sh)
from a disposable checkout of the candidate source. For the polling
build, reverse the changes to
`apps/server/src/workers.rs` and `apps/server/src/workers/direct_delivery.rs`
between `f0ca1c9a` and the candidate, keeping the same test fixture.
The instrumentation adds a test-only tracing dependency. Update the
scratch lockfile and run this command against a disposable PostgreSQL 19
service using the [development guide](../../../development.md#continuous-integration):

```sh
cargo test -p azami-server --lib postgres_team_close_receipt_signal_trial -- --ignored --nocapture
```

One run gives five samples per condition. Alternate the two builds over
four paired blocks. The [fixture source](team-close-receipt-signal-fixture.rs)
contains the exact SQL trace boundary.

## Results

The polling build disabled the product changes in `39084b6c` on top of
`f0ca1c9a`. The receipt-signal build enabled them. Both used the same
instrumented fixture, debug build profile, macOS arm64 host, and
PostgreSQL 19.0 in an isolated container. Host one-minute load was 15.33
at entry and 7.89 at exit. Each row has 20 samples. The
[sample file](team-close-receipt-signal-samples.tsv) preserves block order.

| Build | Condition | EndRun p50 / p95 (ms) | SQL exchanges p50 / p95 | Notice lookups p50 / p95 | EndRun range (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| Polling | Receipt | 172.042 / 186.640 | 61 / 61 | 3 / 3 | 158.517–217.044 |
| Polling | Unconfirmed | 5025.770 / 5033.336 | 152 / 152 | 49 / 49 | 5017.257–5067.559 |
| Polling | Disconnect | 5028.118 / 5035.176 | 152 / 152 | 49 / 49 | 5018.232–5047.091 |
| Receipt signal | Receipt | 121.632 / 128.948 | 61 / 61 | 3 / 3 | 95.054–332.036 |
| Receipt signal | Unconfirmed | 5036.520 / 5040.579 | 60 / 60 | 3 / 3 | 5024.798–5042.429 |
| Receipt signal | Disconnect | 5036.056 / 5047.737 | 60 / 60 | 3 / 3 | 5024.432–5051.132 |

The signal reduced the time for the confirmed response with the scripted
handoff. That cohort used the same median SQL exchange count. Its signal
range includes one 332.036 ms observation. Host load was shared, so the
elapsed figures describe these cohorts. Unconfirmed and disconnected
closes kept the five-second wait. Their median SQL exchanges fell by 92
per EndRun and direct notice lookups fell from 49 to 3. The status count
also includes other status reads in the EndRun path.

All 120 measured closes returned the expected confirmation result and
recorded one End Event. The normal fixture checked the same three
conditions on SQLite and PostgreSQL 19. Existing tests cover a recipient
reconnecting and closure without an eligible recipient.

## Decision

Use receipt notifications within the existing handoff window. Check
the Ledger after a matching signal and leave time for one final read
before expiring the wait. The repeatable reduction in SQL exchanges for
unconfirmed closes supports the change.
