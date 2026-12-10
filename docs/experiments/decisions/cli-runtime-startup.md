+++
date = "2026-12-11"
area = "CLI"
title = "Reduce CLI runtime startup cost"
status = "Adopted"
experiment = "Compare synchronous help and version output, then a one-worker Tokio runtime for short-lived commands, against the current CLI."
result = "With 30 A/B pairs per case, synchronous help and version saved 8.70–9.39% of instructions. One worker then saved 5.45% for config explain and 5.67% for status against an unavailable endpoint. Output and exits matched."
reason = "Both changes exceeded the preregistered instruction threshold. Keep the default worker count for Server and Worker. Shared-machine elapsed-time variation limits timing claims."
details = "[CLI runtime startup](../config/cli-runtime-startup.md)"
+++

## Initial survey

The release-profile binary at `3e0e7ef` was measured on an AMD Ryzen 9
9955HX (32 logical CPUs) with Linux, Rust 1.100.1, warmed file caches,
loopback HTTP through a measurement proxy, and a disposable SQLite
database on tmpfs. The concurrent load was about 32–42 on the one-minute
load average during the sampled series. The survey captured 3,300 CLI
invocations and 7,300 HTTP request/response pairs. A Worker sent its
first observation, but the survey harness did not renew its lease.
Every recorded request succeeded. Quiet conditions, TLS, and
long-running Worker behavior were unmeasured.

The default arm of the A/B series recorded initial output p50/p95/p99
of 5.068/6.180/7.350 ms for `--help` and 8.523/10.298/13.657 ms
for Operator `status` (100 launches each). One Tokio worker reduced
the average retired user instructions for help from 3,417,882 to
2,652,178 over 20 measurements per arm. The survey's elapsed-time
comparison was inconclusive under its A/A variation criterion.

## On hold for v0.0.2

- **Assignment creation and replay.** For 100 new Assignments the
  median initial CLI response was 39.535 ms and median summed HTTP
  time was 25.114 ms. Median CreateAssignment RTT rose from 4.342 to
  15.381 ms between the first and last groups of 25. History growth
  and run order varied together. Measure replay and writes separately
  with fixed histories before changing the issuance path.
- **Status and Inbox read replay.** Median request RTT on the short
  Run was 0.815 ms for Operator status and 1.019 ms for Member Inbox
  (100 requests each). The savings from changing replay are unmeasured.
  Compare longer histories before changing the read path.
- **Protocol negotiation and connection setup.** Median Operator
  status Handshake RTT was 0.362 ms (100 requests). Connection
  preparation and TLS were unmeasured. Measure them independently
  before considering connection reuse within an invocation.


## macOS and Linux first-output follow-up

The [first-output profile](../config/cli-runtime-startup.md#apple-silicon-first-output-profile)
at `e3ef704` used 100 unprofiled timings and 200 profiler launches per
command on each host. The Member reads took longer than Operator status
on both hosts, but their local observation, credential exchange, and read
times were not isolated. Keep the Member path and clap/Fluent startup
changes on hold.

Measure Rustls root-store construction separately from network and
protocol work. Consider skipping that construction for plain HTTP in
v0.0.2 if elapsed time improves and the transport change stays limited
in scope. Preserve HTTPS certificate verification, validated origins,
and redirect handling. Defer a larger change or an inconclusive result.
