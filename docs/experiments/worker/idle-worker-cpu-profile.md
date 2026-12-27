+++
date = "2026-12-28"
topic = "worker"
trial_kind = "cpu"
title = "Profile idle managed Worker CPU after sweep-local PID enumeration"
status = "On hold"
reason = "Removing every measured full PID enumeration would save at most 9.4% of total Worker CPU in the 13-pane run. The profile does not justify a change."
revisit_when = "Repeat the 45-second, 13-pane profile if a count-only change preserving fresh proof reads can credibly remove at least 10% of whole-Worker CPU."
+++

# Idle managed Worker CPU after sweep-local PID enumeration

## Preregistration

Profile commit `63e23668dfd39791d9b7a1d376080354853fddf1` using the
[previous idle fixture](managed-worker-sweep-pid-enumeration.md). Start
the same managed Worker parent and child, a disposable TLS Server
backed by SQLite, and Herdr with 0 or 13 substitute Claude panes.
Take one 45-second profile per pane count in that order. Keep the
physical host's ambient load and leave the fixture idle in the measured
interval. Compare call counts for the two pane counts and against
completed sweeps. The samples can identify pane-dependent work and
per-sweep counts. They do not establish a CPU scaling curve.

Time selected synchronous functions using the thread CPU clock and
subtract timed child scopes. Batch the stopped-job scan's individual
terminal reads under one timing boundary. Compare function time to
process CPU time and report CPU outside the timed scopes separately.
Record process RSS at both boundaries and count encrypted TCP payload
in both directions through a private loopback proxy. Compare the
estimated savings of a duplicate-read removal to 10% of measured
whole-Worker CPU. Preserve all fresh owner, terminal, generation, and
stopped-job checks.

## Conditions

The only product baseline was the pinned commit above. The overlay
was used only for these debug builds with Rust 1.101.0 and Herdr
0.9.5. The host was an Apple M5 Pro with 18 cores, 64 GB RAM, and macOS
27.3. All processes ran on the host with other jobs active and no
injected load. The one-minute load average for 13 panes was
34.44 to 34.10 at the boundaries. In the settled 0-pane run it was
38.80 to 30.07. The earlier comparable 13-pane trial recorded 1.47 CPU seconds without the additional function
instrumentation. This profile recorded 1.80 seconds. Differences in
load and instrumentation prevent attributing that difference to the
product.

The first overlay build failed on a malformed fixture comment and
was rebuilt. One launcher invocation exited before either fixture
started. The first 0-pane capture started before the child finished
its initial configuration discovery. It recorded 164 environment
reads in the child, so it is retained as a setup observation. The
replacement 0-pane capture begins after the first completed
reconciliation sweep of both Worker processes.

The fixture uses `team/create` with substitute Claude peers. It
starts its own Server, Worker parent and child, Herdr socket, and TLS
profile. The network counter covers encrypted TCP payload bytes
forwarded between Worker and Server during the idle interval. It
excludes transport headers and retransmissions. There are no fixture
CLI requests during that interval. CPU deltas derive from cumulative
process counters printed to 0.01 seconds. RSS is an endpoint
observation, with no claim about peak memory.

## Results

### Worker profile

The ranking uses combined parent and child thread CPU. Call counts
include every instrumented invocation ending within the interval.
The stopped-job row counts individual calls to `process_terminal`,
timed as a batch within each foreground proof. The PID enumeration
row counts full lists. Parent and child respectively completed 12
and 13 sweeps in the 13-pane profile. Both started 12 sweeps within
the interval, with one full list per initiated sweep. The child also
completed a sweep started before the interval.

| Rank | Function | 0 panes, parent / child calls | 13 panes, parent calls / CPU | 13 panes, child calls / CPU | Relation to pane count |
| ---: | --- | ---: | ---: | ---: | --- |
| 1 | [`Wire::decode_frame`](../../../plugins/herdr/src/observation.rs#L2208) | 9 / 9 | 794 / 117.321 ms | 823 / 123.702 ms | More host replies as pane proofs increase |
| 2 | [`process_terminal` in the stopped-job scan](../../../apps/worker/src/foreground.rs#L183) | 0 / 0 | 133,640 / 111.029 ms | 142,192 / 119.875 ms | One traversal per qualifying pane, also scales with total host PIDs |
| 3 | [`process_ids`](../../../packages/plugin/src/claude_process.rs#L455) | 0 / 0 | 12 / 81.394 ms | 12 / 87.823 ms | One full list per sweep that needs one, shared across panes |
| 4 | [`PlainClaude::routes`](../../../apps/worker/src/claude/plain.rs#L293), exclusive | 90 / 89 | 88 / 53.112 ms | 88 / 52.668 ms | About two route scans per second. The per-scan work increases with registrations. |
| 5 | [`read_claude_registration`](../../../packages/plugin/src/claude_process.rs#L193) | 0 / 0 | 1,298 / 48.324 ms | 1,308 / 48.768 ms | More reads when there are registered Claude panes |

The 13-pane Worker CPU was 0.89 seconds in the parent and 0.91 seconds
in the child. Each foreground proof used about 868 terminal reads in
the parent and 867 in the child. All timed scopes accounted for
0.466 and 0.491 seconds,
about 53% combined. The remainder includes runtime, other host and
Worker code, kernel work outside the instrumented scopes, and probe
overhead. The ordering is for the instrumented functions. It does not
rank individual functions in the uninstrumented remainder.

At 0 panes each Worker completed nine sweeps. The parent used 0.07
CPU seconds and the child 0.05. The nine Herdr decodes per process
used 0.143 and 0.144 ms. The route scans used 6.148 and 5.884 ms,
respectively. The 0-pane setup sample also exited 0, but its parent
and child each used 0.07 CPU seconds, including the startup work
noted above. Both eligible profiles exited 0.

### Idle transport and Server

| Panes | Interval | Worker → Server | Server → Worker | Server CPU | Server RSS start → end |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 45.154 s | 2,007 B | 625 B | 0.10 s | 38,880 → 39,472 KiB |
| 13 | 45.164 s | 9,433 B | 1,481 B | 0.12 s | 42,288 → 43,072 KiB |

The 13-pane run took 53.84 seconds including fixture setup and
teardown. The settled 0-pane run took 52.21 seconds. The 13-pane
combined transport rate was approximately 242 B/s.
This aggregate includes idle protocol traffic. It does not identify
the RPC responsible for each byte.

## Decision

Close the count-only investigation at this revision. Consider only
replacing macOS's full `sysinfo` refresh in `process_ids` with a
safe PID-only list at the existing read boundaries. That avoids
collecting unused per-PID fields, with an estimated 10–20 changed
product lines including a dependency declaration, plus its generated
lockfile changes if a new wrapper is required. Even eliminating
the entire measured function would save at most 0.169 CPU seconds
per 45 seconds, or 9.4% of total Worker CPU. The earlier measured bound
was 0.138 / 1.47 seconds, also 9.4%. The replacement still has to list
the PIDs, and its membership equivalence was not tested.

Keep the current fresh host replies and live stopped-job reads. The
profile did not identify a removable call in either larger bucket
with the same read boundaries. No product changes were made.

## Originals and cleanup

SHA-256 of the restricted originals manifest:
`2a2c56a6097ec9b6955587cfaaac95ce26cf03124254a08c547846d0c6f01b80`.
It identifies the setup and eligible traces, CPU and RSS snapshots,
binary digests, both measurement overlays, and the failed build.
Ask the maintainers for access by manifest checksum. There are no
missing originals. The three fixtures stopped and their measured
processes exited. The verified staged binary copies and disposable
overlay checkout were removed. The original data and overlays were
retained.

## Revisit conditions


Repeat the 13-pane workload if a candidate removes at least 10% of
whole-Worker CPU while preserving the current read points, process
generation checks, and stopped-job proof. Compare on the same
machine and PID population and verify equivalent lists and rejection
behavior before considering a PID-only enumeration.
