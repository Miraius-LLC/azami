+++
date = "2026-12-24"
topic = "check"
trial_kind = "diagnosis"
title = "Count loopback connections in the Message read fixture"
status = "On hold"
reason = "Both serial runs used 39 client and 39 proxy upstream connections. Only three client connections read the Picker view after a Worker notification."
revisit_when = "If a fixture or product change proposes eliminating connections, repeat the exact serial case with route counts and verify the original authority and replacement assertions."
+++

# Message read fixture connections

## Preregistration

Count successful loopback connections in
`apps/azami/tests/shared_entry_compat.rs::message_reads_and_lookup_use_shared_entry`.
Separate fixture proxy ingress and egress, logical callers, and readiness
checks. Compare the host TCP PCB count immediately before and after each
single test as a secondary observation. The host count includes other
processes and both endpoints of a local connection.

Start from `9c4ac5661`. Keep the normal SQLite backend, CLI commands,
authority checks, failure injections, and both Server replacements.
Instrument the existing proxy to count successful accepts and upstream
connections without changing its routing or fault behavior. Classify
connections by the observed request routes. Run the exact test with one
test thread. Do not overlap the runs. Repeat a baseline to check whether
the composition changes. If repeated readiness or observation polling
accounts for most of the connections, retain the contract using the
smallest readiness signal or connection reuse and compare the patched
fixture against the same baseline. Retain startup failures as failures.
If command coverage or product transport construction dominates, keep
the fixture behavior and report the attribution.

## Conditions

The pinned source was `9c4ac5661`. The measurement temporarily added
accept, connect, and route logging to the proxy, then removed it. Tests
ran on an Apple Silicon macOS 27.3 workstation with 18 logical CPUs using
the debug test profile and the pinned Rust toolchain. Builds used one
Cargo job. Existing activity on the shared host continued. The check
queue's load averages at admission were 8.04, 9.81, and 13.06 for the
initial instrumented run, the pair with complete route logging, and
the clean-source check.

Build the `shared_entry_compat` test target, then invoke its test executable
with `--exact message_reads_and_lookup_use_shared_entry --test-threads=1
--nocapture`. Read `sysctl -n net.inet.tcp.pcbcount` on either side of the
test process. Instrumentation counts the traced origin only. At this
revision the test uses inherited API and health listeners and a Unix
socket readiness byte for all three Server starts. The Herdr fixture
also uses a Unix socket.

## Results

| Run | Proxy accepts | Proxy upstream TCP connects | PCB before → after | PCB change | Exit |
| --- | ---: | ---: | --- | ---: | ---: |
| Initial route subset | 39 | 39 | 272 → 383 | +111 | 0 |
| Full routing A | 39 | 39 | 237 → 358 | +121 | 0 |
| Full routing B | 39 | 39 | 358 → 424 | +66 | 0 |
| Clean source after removing the counters | — | — | 326 → 442 | +116 | 0 |

Both instrumented A/A samples produced the same 78 successful TCP
connections. The host PCB changes varied by 55 entries, which limits
that counter to a cross-check for socket pressure. The two sides of a
loopback connection can remain represented in the PCB table.

| Frontend connection purpose | Count | Matching proxy upstream |
| --- | ---: | ---: |
| Seated CLI traffic | 29 | 29 |
| Worker subscription and unary traffic across three generations | 6 | 6 |
| Picker view after each of the three Worker observations | 3 | 3 |
| Initial Team creation | 1 | 1 |
| Total | 39 | 39 |

The fixture starts 24 individual CLI invocations. Fault injection and
Server replacement add five CLI connections across those invocations.
The ordinary Prepare and Execute requests share a connection, as the
test already asserts. Each Worker generation has one long-lived
subscription connection and one for observation and other unary RPCs.
The Worker startup helper uses a watch notification before each Picker
view. Both runs logged one Picker view per generation and no duplicate
Picker-view RPC during startup. The proxy opens one upstream TCP
connection for each accepted frontend connection.

The [route samples](message-read-fixture-connections.tsv) record both
sides and the observed routes using per-run connection numbers.
Their SHA-256 is
`09a09b3e21e30db31a832a435333f89f0131d8144c58973ec01a5ca8d81c117c`.
The complete route logs had SHA-256
`367672b9caaafd2d7030a3b7c8723dfe816070117f2ef76232f6ae69c8901b83`
and
`2d8a525598329b8f26d1aa0613d67a7fa224e1608a086b7dd0e5fc736ab03a8e`.
The instrumented binary SHA-256 was
`9c0deb8ccee5ba8776c453ead5e92c7ed1016715c9764d2f7d52ba1736394f7c`.
The clean-source binary SHA-256 was
`dc313346666342ef325e885bbe394dd6ea1ae077cf85599ec3660d69c5247bdc`.

## Decision

Keep the fixture and product behavior. Waiting generated three frontend
connections, about 8% of the total frontend count. The fixture's two-leg
proxy, individual CLI boundaries, Worker generations, and explicit fault
cases account for the rest. No A/B code candidate was justified for the
wait path. The before and after documentation revisions have the same
fixture source and no connection reduction.

The in-process Operator client uses a new transport per unary attempt.
It opens distinct connections for the initial Picker read and Team
creation even though both operations use the same logical client. That
follows [formation attempt construction](../../../packages/client/src/lib.rs:3051)
and [transport creation](../../../packages/client/src/lib.rs:3093).
Connection pooling at that product boundary was outside this fixture
review. The pressure of a given connection count depends on operating
system limits and concurrent activity.

## Revisit conditions

For a proposed fixture or product change, repeat the exact serial test
with route counts and the same authority, fault, and replacement
assertions. Check allocation failures separately from the host-wide PCB
count. See the [loopback incident review](../../reviews/loopback-test-timeouts.md)
for the overlapping stress run.
