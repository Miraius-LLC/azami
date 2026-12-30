+++
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Measure Task creation replies during a Worker capacity burst"
status = "On hold"
reason = "All 28 creation replies arrived before handoff, even on the incident build. The 25-second CLI delay remains unconfirmed."
revisit_when = "Repeat the same batches through the real CLI with a representative Ledger if a creation reply stalls again."
+++

# Task creation replies during a Worker capacity burst

## Preregistration

Exercise the Server command with 20 Tasks in groups of four, followed by
groups of two and six. Start each group when all replies for the preceding
group have returned. Use one seated Team, one isolated SQLite Ledger and
a single Worker subscription. Each Task has a distinct window. Do not
poll the Worker subscription until all 28 replies have returned. Measure
time from entry to a command reply and until each group finishes. Then
record handoffs with and without an injected reconnect after the first
capacity refusal. Hold the recovery clock fixed for the fault so that a
scheduled retry cannot hide a lost wake. In a separate control, cut the
Worker connection immediately after a Task commits and require its reply
before any replacement can connect.

Compare 8ddf22caf and 81b9b61a6 with the same test fixture on macOS arm64.
Run one warm-up for each build, three A/A pairs and three alternating A/B
pairs. Preserve failed runs. Require all replies to return within five
seconds per group, no duplicate handoffs, and all 28 handoffs for the
candidate after a reconnect. Inspect the spread of maximum group reply
time across paired samples. The aim is to identify a dependency on
Worker handoff or reconnection. The elapsed times are descriptive.

The first passes used readable fixture IDs, which skip the short reference
lookup. Keep those runs as a control. Repeat the matrix with command IDs
in the form the CLI generates and require the queued offers to carry
their short references. Also run one warm-up and three repetitions on the
incident build, 0928495f2, with the same fixture. An additional untimed
diagnostic allows later Tasks to recover after the first mismatched check
so that the original capacity wait can be observed to completion or to the
three-second fixture timeout.

## Conditions

The paired baseline 8ddf22caf and candidate 81b9b61a6 use the fixture at
c7fa931c2, in `apps/server/src/workers/tests/capacity.rs`. The measured
entry is `create_task_with_authority` in
[run_commands.rs](../../../apps/server/src/run_commands.rs#L1085). The
normal RPC calls the same function after the seating and admission
checks. The fixture supplies an already-authorized Member directly.
Each test uses a fresh SQLite database and holds Worker subscription reads
until all 28 requests reply. The test doubles provide observations and
handoff Receipts. The wall-clock gaps between the reported groups are
omitted. They were irrelevant to the hold condition and are outside this
measurement.

The host was an 18-logical-CPU arm64 Mac with 64 GiB RAM, macOS 27.3 and
Rust 1.101.0. The non-incremental development test build used one shared
check slot. The host was shared. One-minute load averages at the matrix
start and finish were 13.77 and 9.75. No host load was injected. The
samples are dependent on this host, load and Ledger and exclude CLI
startup, sender window verification, Connect transport, and production
database contention.

```sh
cargo test --locked -p azami-server --lib batched_task_creation_ -- --ignored --nocapture --test-threads=1
```

The first fixture run at ee448cb35 was successful as an ordering control,
with all candidate runs completing and all baseline runs refusing the
reconnect ordering assertion. Its timing covered the path without a
short reference. The values below use c7fa931c2. The executable digests
and extracted timing rows are retained with their checksums.

## Results

All 20 scenario runs on 8ddf22caf, all eight on 81b9b61a6, and all eight
on 0928495f2 returned 28 replies before the fixture read any offers.
Every run reported eight queued and 20 capacity deferrals.

| Revision | Repetitions excluding warm-up (held / reconnect) | Largest single creation reply | Largest group reply | Post-commit cut reply range |
| --- | --- | ---: | ---: | ---: |
| 0928495f2 | 3 / 3 | 46.46 ms | 46.60 ms | 2.07–2.40 ms |
| 8ddf22caf | 9 / 9 | 46.18 ms | 46.28 ms | 1.22–1.82 ms |
| 81b9b61a6 | 3 / 3 | 28.58 ms | 28.67 ms | 1.14–2.35 ms |

The putative differences in response speed fall within normal variation.
The A/A max absolute difference for the largest group reply was
33.10 ms in the held case and 15.10 ms in the reconnect case. A/B
differences were +1.22, +15.22 and −12.17 ms (held), and −2.94, +0.03
and +12.16 ms (reconnect). The early-cut control returned the committed
Task ID with `WorkerConnectionEnded` before a replacement subscribed in
every run. The fixture runs through the reference read after the commit.

The standalone held case received all 28 distinct offers on each build.
With the injected reconnect, 0928495f2 and 8ddf22caf checked a different
Delivery first in every run. 81b9b61a6 checked the original Delivery
first and received all 28 distinct offers in all three comparisons and
the warm-up. The candidate's last handoff was 1.25–1.26 s from the start
of submission in the three timed reconnect runs.

The additional diagnostic fixture at 1154f2adf continued after a
different Delivery was checked first. On both 0928495f2 and 8ddf22caf,
27 other offers were handed off, and the original capacity wait remained
unchecked when the three-second receive limit expired. The recovery
clock stayed fixed. On 81b9b61a6, all 28 offers were handed off and the
original wait was the first check. This tests whether the remaining
work can proceed while one Task stays behind. It gives no estimate of
the delay with a running clock.

[Extracted samples](batched-task-replies/replies.tsv),
[test binary digests](batched-task-replies/binary-digests.txt), and
[checksums](batched-task-replies/SHA256SUMS).

## Decision and revisit conditions

Keep the 25-second report open for diagnosis. In the test the command
waits for the database commit and, when an offer was reserved, its short
reference lookup and immediate publication attempt. If the reserved
generation has gone away, the Server responds with the saved Task ID and
the connection-ended status. The recipient's handoff and replacement
stream run independently of that reply. The reported 25-second delay
requires a timed reproduction of the real CLI stages, including Prepare,
Execute, and any reconciliation, on a representative Ledger. Capture
when the commit completes and correlate it with the request and
connection generations. The CLI's sender verification refers to the
sender's live projection. Its transient transport retries and write
reconciliation use the invocation deadline. Those are separate stages
from publishing the recipient's offer. The synthetic ordering fault
does not establish the elapsed time in the incident.
