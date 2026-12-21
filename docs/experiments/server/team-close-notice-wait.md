+++
date = "2026-12-21"
topic = "server"
trial_kind = "diagnosis"
title = "Explain the close delay without a delivery subscription"
status = "Declined"
reason = "The existing closure contract gives windows a bounded chance to receive advance notice, and ordinary dispatch loses its recipient seats after Close."
revisit_when = "Repeat the same Operator close and original Command ID in a disposable Ledger. Reopen timeout attribution if exit 9 occurs without a reply drop, or reconsider the ordering if post-close handoff is required and verified after seat removal."
+++

# Team close with no delivery subscription

## Preregistration

On 2026-12-21, before the new fixture run, the hypothesis was that the
pre-close notice handoff budget explains the reported five-second gap
between the notice and the End Event. Measure CLI elapsed time and the
Ledger timestamp difference from the last advance notice to the End
Event. Check the CLI exit, one End Event for the original Command ID,
notice state, and the outcome of the suggested inspection.

Use baseline `56e92251`, a loopback Server and a disposable SQLite
Ledger. Reuse the CLI round-trip fixture with a live Worker heartbeat,
two observed seats, no delivery subscription, and no open Tasks. Keep
the fixture's configured 1,200 ms unary budget. Run three samples of
the Operator CLI and three of the same EndRun RPC with the optional
notice language omitted, alternating pair order. The latter is a
diagnostic control. Compare the repeated observations within each
condition. Separately drop one real EndRun response at the loopback
proxy after the Server replies and verify its inspection command.

The wait is attributed to the notice path if the notices remain
pending, the End Event follows them by about the five-second budget,
and the omission control closes without that interval. If this is
intentional, retain the specified ordering and verify recovery.
Stop after the six timing samples and one response-loss sample.
Record failures and any trials without the required evidence.

## Conditions

The earlier trial, “Accept eight Tasks on one Worker subscription”
at `3d086d5c`, stopped during PostgreSQL fixture setup. Its last close
notice preceded the End Event by about 5.02 s. Four deliveries remained
waiting, there was one original Command range, and the CLI exited 9.

On the baseline, [the EndRun handler](../../../apps/server/src/run_commands.rs#L1785)
commits advance notices, then awaits the
[handoff check](../../../apps/server/src/workers/direct_delivery.rs#L140)
before attempting Close. A delivered or started notice removes one
recipient from the wait. Without a subscription, there is no Worker
outcome and the timer can run through the full five seconds. The second
write runs after the wait and rechecks the actor, the seats and the
lifecycle constraints. A definitive refusal can withdraw unoffered
notices and correct notices with an actual or possible handoff.

The fixture uses the Operator's normal CLI entry and the real
`FormationService/EndRun` route. The CLI already allows the five-second
notice budget on top of the configured unary budget. The original
PostgreSQL observation alone cannot identify the cause of the missing
reply.

The no-language control uses the fixture's in-process Operator client
with a 4,000 ms unary budget, so its RPC-only elapsed time omits CLI
startup. The within-Ledger timestamp gap is the primary attribution
and the RPC elapsed time is a diagnostic control only.

The rerun used a Linux x86-64 KVM guest with 32 vCPUs and 55 GiB
of RAM, Rust 1.100.1, and the debug test profile. The one-minute
load average was 16.76 at entry to the shared check slot. The
samples ran sequentially in the same fixture, using SQLite on
`/dev/shm` and loopback HTTP. The fixture reused its warm startup
state across the fresh Teams, and no other benchmark workload
was introduced. Host background work was not isolated.

Apply the [measurement-only overlay](team-close-notice-wait/fixture.patch)
to a disposable checkout of `56e92251`, then run:

```sh
AZAMI_TEST_WORKER_SQLITE_DIR=/dev/shm cargo test --locked -p azami --test cli_smoke sqlite_team_close_notice_wait_trial -- --nocapture
```

The CLI binary SHA-256 was
`1f23fb805095e0b25823e5efde05e742b304ebd3731d0e3135ed7c803f4ae0ae`.

The first SQLite attempt stopped at the post-close notice assertion
with exit 101. It expected `pending` but observed `suppressed`. The
[notice read](../../../packages/storage/src/ledger/message_notices.rs#L489)
reports suppression once the original destination is gone. The rerun
checks for unconfirmed handoff in the successful reply and suppression
in the post-close notice read. The measured boundaries and sample count
are unchanged. The [incomplete attempt](team-close-notice-wait/first-attempt.txt)
yielded no sample rows. Original
test output SHA-256:
`1d18580f22bc0d1a9a616229eb9b0c137649d74d03672606a69f03e4549bca44`.

## Results

| Condition | Samples | Elapsed p50 / p95 / p99 (ms) | Last notice to End (ms) | CLI exit |
| --- | ---: | ---: | ---: | --- |
| No subscription, ordinary close | 3 | 5,033.77 / 5,043.58 / 5,043.58 | 5,004 in each | 0 in each |
| No-language control, RPC only | 3 | 5.28 / 6.94 / 6.94 | No notices | No CLI |
| EndRun reply dropped after HTTP 200 | 1 | 5,037.50 | 5,003 | 9 |

The ordinary CLI range was 5,031.15–5,043.58 ms (12.43 ms
within-condition spread). The control ranged from 4.85 to 6.94 ms
(2.09 ms spread). Tail percentiles use nearest rank and are
descriptive with these sample sizes. The size of the wait comes
from an explicit Server timer, while the command wall times depend
on the machine. There was no candidate implementation.

All seven Teams recorded one End Event with the original Command
ID. The ordinary CLI reported both Roles as unconfirmed. The
forced-loss case returned `client_outcome_unknown`. The suggested
`azami team show --team=TEAM_ID --operator` showed `ended: true`.
Reissuing the same Close with the original Command ID returned
`closure_notice_status: replayed` and the Ledger still had one
End Event and two advance notices. The original PostgreSQL exit 9
was not reproduced without the injected reply loss in this SQLite run.

The [samples](team-close-notice-wait/samples.tsv) and
[checksums](team-close-notice-wait/SHA256SUMS) preserve the public
evidence. The full rerun output SHA-256 was
`532802b27a9cd9523f32a067117630485a424d682663a04f9353d0247b899a51`.
The test stopped the fixture heartbeat and Server and released its
private temporary Ledger and sockets.

## Decision

Keep the existing ordering. The
[closure contract](../../../openspec/specs/herdr-formation-picker/spec.md#requirement-review-and-close-the-current-team)
gives active windows a bounded chance to receive advance notice, then
allows Close even with unconfirmed handoff. The
[dispatch lookup](../../../apps/server/src/workers/direct_delivery.rs#L518)
uses the current recipient seat. [Closing the Team](../../../packages/storage/migrations/sqlite/0020_direct_delivery.sql#L38)
removes those seats, so swapping Close and dispatch would lose that
delivery route. The deferred-notice design would need explicit
post-close delivery authority and a different notification contract.
No product code or deadline change was selected.

## Revisit conditions

Repeat the two-seat no-subscription Operator close with the same 1,200 ms
unary budget. Reopen the timeout diagnosis if a fresh SQLite or PostgreSQL
fixture returns exit 9 without the response drop. Capture the client
deadline, initial notice registration time, last notice and End Event
times, and writer and response timings for the same Command ID. Reopen
the ordering decision if post-close notification is required and a
candidate can show one End Event, no late delivery to the wrong window,
and notice handoff after seat removal.
