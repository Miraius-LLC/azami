+++
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Attribute seated command latency across CLI, RPC and PostgreSQL"
status = "In progress"
reason = "Separate live client-side costs from the isolated Server and database profiles."
+++

# Seated command latency from CLI to PostgreSQL

## Preregistration

Use the deployed revision, `df164d9f`, for numeric timing probes. Prepare
a disposable source archive, leaving product code in the worktree
unchanged. Record per-command wall time and local authority, each RPC,
and each connection including TLS where used. Protect names,
addresses, arguments, credentials and response bodies. Verify the
fixture's observable exit and result in every measured operation.

The live cohort is limited to 20 invocations of each read-only command.
Interleave Team status, first-page Task list and Message Command ID
lookup. Use 12 samples each and an isolated `--version` startup control.
Use a known sender-owned Message if available. An unknown synthetic
Command ID is an explicit negative lookup cohort otherwise. Never send
a live Message. Measure only the CLI boundary on live infrastructure.
Record the supplied live baselines separately.

For the disposable release fixture reuse the 10,000-Event Team and
verified synthetic panes from the
[writer experiment](ledger-lock-contention.md). Include successful
sender receipt lookup and same-Team Message submission. Count Server
RPCs, SQL statements, transaction boundaries and query elapsed time from
correlated Server spans. Use PostgreSQL 19 over loopback and measure a
warm, single-connection SELECT 1 reference. Account separately for
pool/driver overhead, lock wait, replay and serialization where
observable. Preserve monotonic clocks within each process and subtract
only correlated elapsed intervals.

Interleave 0, 2, 15 and 40 ms additional RPC round-trip delay in the
disposable path. Split each delay across request/response around the
actual transport. Measure requested versus realized time to identify
timer rounding. This isolates serial RPC sensitivity and excludes
added TCP/TLS handshake delays, packet loss, queueing and retransmits.
If practical, separately vary the database link using a disposable
loopback proxy. A fit to live numbers establishes plausibility only.
Record all measured and stopped attempts, numeric originals and SHA-256
with the generated index.

## Conditions

Pending.

## Results

Pending.

## Decision

In progress.

## Revisit conditions

Vary the API and PostgreSQL links independently under the same fixture.
Pair a fresh live client trace with redacted Server timings before
assigning a live RPC residual to PostgreSQL.
