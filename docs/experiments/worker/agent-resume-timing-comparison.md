+++
date = "2026-12-31"
topic = "worker"
trial_kind = "latency"
title = "Compare Claude and Codex delivery after resuming"
status = "On hold"
experiment = "Compare the same queued Message and resume operation on two Azami builds."
reason = "The quiet Claude reopening ranges overlap across three pairs. The earlier shared-load samples remain descriptive."
revisit_when = "Capture the Codex close notification on the isolated two-to-one transition and reproduce the Claude wait with the observation and SessionStart order controlled."
+++

# Delivery timing after resuming Claude and Codex

## Preregistration

Compare `3922c4137` with `549c7a4c9` using the same real CLI binaries and
loopback model responses. Each isolated world uses a disposable SQLite Ledger,
Worker, profiles, and terminal. Use one short Message per sample.

Run the Codex comparison first, once per revision. Switch to a saved alternate
conversation, queue the Message to the original seat, and select the original
conversation with `/resume`. Record original display, the first sole eligible
thread, Worker observation, the Server's committed delivery claim, and first
exact input. Any phase over 500 ms merits attribution. Require one input in the
original conversation and zero in the alternate conversation.

Run three alternating old and new Claude pairs. Close the original terminal,
record one Message, reopen the same conversation in a new terminal, and record
the first exact input. Require the shared Team check and one exact input.
Retain failed and incomplete attempts. The sample counts can describe these
runs, with no stable machine-independent speed estimate.

## Conditions

The ordinary terminal entry point is
`tests/e2e/src/scenarios/task/write.rs`. The managed Codex comparison uses
`plugins/herdr/examples/e2e/scenarios/message/mod.rs` with the isolated resume
fixture. The Worker reports through `apps/worker/src/host.rs` and the Server
claims the direct Message in `apps/server/src/workers/direct_delivery.rs`.
No provider credentials are passed into the world. Model responses come from
the local fixture.

The two debug builds ran on an Apple M1 Max with macOS 27.3. The
ordinary Claude binary was Claude Code 2.1.358. The managed Codex case
used Codex 0.180.0 and Herdr 0.9.5. The samples ran serially under the
shared check runner. The workspace was otherwise active. Raw logs
record the load at the start of each sample. End-of-sample load and
companion-slot work were not recorded. In the third Claude pair the
one-minute load started at 17.23 on the old run and 25.94 on the new run.

## Results

The eight samples describe delivery and per-run timing under shared load.
They are excluded from estimates of the effect of changing builds.

### Managed Codex returns to the original conversation

Times are milliseconds from the return command, one sample per revision.

| Revision | Display | Only eligible thread | Worker observation | Server observation | Server claim | Worker input begins | Exact body observed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `3922c4137` | 134 | 60,099 | 60,516 | 60,517 | 60,521 | 60,521 | 60,832 |
| `549c7a4c9` | 131 | 2,093 | 5,144 | 5,145 | 5,148 | 5,148 | 5,431 |

Both conversations acquired the exact input once, with zero copies in
the alternate conversation. The old sample exceeded the fixture's
ten-second condition and exited 1 after observing the input. The new
sample exited 0. Display to observed input was 60.698 and 5.300 seconds.
The time sample for the only eligible thread uses the fixture's polling
interval, and exact input uses a 100 ms polling interval.

On the new build, 3.051 seconds elapsed from observing the sole eligible
thread to the Worker sending the corresponding pane observation. The
Server accepted the update 1 ms later and had committed the direct
Message claim by 5.148 seconds. This claim authorizes dispatch of the
direct Message. The Task-specific `BeginDeliveryInput` path is outside
this case. The observed input arrived 283 ms after the Worker began
its input path.

### Claude resumes in another terminal

| Pair | Old resume to input (ms) | New resume to input (ms) |
| --- | ---: | ---: |
| 1 | 324 | 310 |
| 2 | 266 | 269 |
| 3 | 255 | 303 |

All six samples reopened the same conversation in a different terminal.
Each saw exactly one queued body, passed the Team check, and exited 0.
The observed old range was 255–324 ms and the new range was 269–310 ms.
The old and new timings were collected under unequal load and cannot
be used to compare build performance. The roughly five-second report did
not reproduce in this isolated ordinary-terminal workload.

### Original evidence

The timing probes only emit diagnostics or observe the fixture's input
history. The original run logs and the paired harness patches are
retained as experiment artifacts.

| Artifact | SHA-256 |
| --- | --- |
| `i83-head-1.log` | `f45c9f37cd1658838ec47b23b28be65547e1f520b6528e8d86c94cd482ca38e1` |
| `i83-old-1.log` | `6dd0e5fe78fd7905ad188bd9261ebeaf924866e424f4cd7af76882e715d3ac42` |
| `i87-old-1.log` | `043d32523669d01d7bbb39822922f10e0554c6b95dc8e4c704e1aa41309f4f04` |
| `i87-old-2.log` | `e07bfeddcbbb68c3a3419e40b8e400af8a3328c528012374ef68ab34018442a6` |
| `i87-old-3.log` | `b9c91d015896bb2887dc34e143083bcb765a7afb582036f949f8d7eca410d7ad` |
| `i87-head-1.log` | `444fd1f99caefc6897eac840737700fcfba7f4f735d6e6c9ecd918f51f21e490` |
| `i87-head-2.log` | `31d4cc266d54a0f910a6cd98180b8fb2d63de48d48821a3860048b2bd3886055` |
| `i87-head-3.log` | `db47f226a2ff8a64c6adaf6ebf7433aac58cb6f3884541e046501a63d30d5c48` |
| `old-harness.patch` | `6a6318a019782e60053520f27ef9701a86e69660b17af4390cb566ff1f69ba45` |
| `head-harness.patch` | `34fa79c49343d8042af457a22e5a4db0bbea82d2b6cd3f0e791c68eb19cb250f` |
| `i83-two-roots-red-run.log` | `04db2b6c4320b7c2411009403cdea806c1d61f2055c7a3f171503858fb04aae8` |

### Quiet Claude reopening on December 31, 2026

The same real Claude Code CLI and loopback model ran with the ordinary
terminal fixture at `tests/e2e/src/scenarios/task/write.rs:361`.
The companion check slot stayed idle. One-minute load at the sample
boundaries ranged from 8.32 to 10.25. The experiment alternated
instrumented development builds `3922c4137` and `147ae6eb5`. All six
runs exited 0 with one exact body in the reopened conversation.

| Pair | Before, reopen to input (ms) | After, reopen to input (ms) |
| --- | ---: | ---: |
| 1 | 223 | 260 |
| 2 | 218 | 227 |
| 3 | 223 | 222 |

The ranges overlap (218–223 ms and 222–260 ms). Three pairs with no
same-build control show no clear speed difference. The
[quiet Codex comparison](codex-thread-close-observation.md#quiet-comparison-on-december-31-2026)
reports its own operation and measurement boundaries.

The original logs are restricted. Authorized readers can request access
from the maintainers with this record and the log checksum.

| Artifact | SHA-256 |
| --- | --- |
| quiet-i87-old-1.log | `e1a235fa45b78421de57eb1d35c4deca30216c0bb5c56cbf2561365564cbec72` |
| quiet-i87-old-2.log | `2fcbb2a03eadfe44cf2a87ee43dc8dece6452ff853b9077cce7b3b76ebff1177` |
| quiet-i87-old-3.log | `dff0e53c4e69ee1b6cbb3054443af95c557bfca20b0bbd78d004f786a082977c` |
| quiet-i87-head-1.log | `b6280d32ec783747beea5fef6613f70f29946f48ae7a6184ad4c8d31915b3671` |
| quiet-i87-head-2.log | `5adcd25500762a55559cd1a46b47ab0e33fde2802200719471b2527d5912f985` |
| quiet-i87-head-3.log | `39bdab2fffaf60931d74d4fb1bfb86445b9f549602203ae858316c94d07c4404` |

## Decision

The elapsed times describe individual Codex runs under shared load.
The largest remaining interval in the new sample is before the Worker
publishes the recovered observation. The quiet Herdr reconciliation
interval is five seconds. The current dedicated App Server watch is kept
for the empty-thread case and listens for `thread/started`. Two eligible
roots cause the probe to return without a watch. Live App Server
notification arrival was not captured in this comparison.

A possible change is to keep that same verified App Server connection
while two eligible roots are present and recheck on `thread/closed`.
A notification would only wake the existing observation path. The
input path still needs exactly one eligible root, the same verified
window and process, and the current seat. The estimated production
change is 20–30 lines in the Worker conversation probe.
In the protocol stand-in, the two-root case failed because the observation
probe returned no watch. The same test exercised its existing empty-root
cases before reaching that failure.

The Claude data provide delivery evidence for the two revisions on this
workload. The source revisions contain other changes and the harness
did not control which of the resumed observation and SessionStart
arrived first. Machine dependence is undetermined.

## Revisit conditions

For Codex, capture `thread/closed` during an isolated two-to-one transition
with the supported CLI. Before repeating the timing, keep the companion
slot quiet and record start and end load and slot occupancy for each run.
Require a read-only reprobe and observation before
the existing quiet refresh. Compare the same return operation and confirm
that a competing live root, a changed window or process, and a lost socket
never authorize writing. Preserve the empty-to-started behavior and the
exact-once original-conversation check.

For Claude, use a host sequence that reproduces the five-second wait, or
hold SessionStart until the resumed conversation is observable. Compare
hook release to exact input using alternating pairs and separately retain
resume-to-input timing.
