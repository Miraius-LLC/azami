+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Installed Team, Node and local CLI latency"
status = "On hold"
reason = "Baseline only. Use the measured phase to select the next investigation."
revisit_when = "Use the same installed command, fixture and thresholds after a candidate change."
+++

# Installed Team, Node and local CLI latency

## Preregistration

Measure the installed arm64 `8c113febfe2abf9a5fa2c9a7b9ade424992444ea` binary from process launch through exit. Use the deployed Server only for seated read commands. Use a disposable PostgreSQL 19 restoration of a stopped dump for writes that reach the Server. Restore without original owner or grants and run ANALYZE. Use a private temporary home for local writes.

Run cohorts serially in the reserved shared window. Record pre/post load and 20 warm samples per case (two blocks of ten), following two uncounted warm-ups. Report successful commands separately from refusals and errors. Compute empirical nearest-rank p95/p99 and the median of the selected status group. Mark p50 or p95 ≥500 ms red, and p95 ≥100 ms yellow. An expected refusal measures the refusal path. Stop a cohort at two minutes. Classify timings outside the reserved window as reference. No product candidate was preregistered.

Inventory comes from root help, setup help and the Team, Node, Server Node and skills groups. Node-filtered Team list and the known recovery and cancellation queries are outside this trial. For a Server query with an observed tail, use at least ten executions on one PostgreSQL session and compare the first five with later executions. Distinguish SQL execution time from the rest of the CLI path.

## Conditions

- Current installed CLI and known-good binary digest below. The read-only
  cohort runs in a Member seat against the running Server. Successful
  `team list` was also exercised in the copied database from a fixture
  coordinator because the live Member receives a permission refusal.
- The Team cohort uses a fake terminal provider and a measured-build
  Server, Worker and CLI; the preparatory bound-listener process is a test
  binary. HTTP loopback in that fixture and deployed HTTPS are distinct.
  Use the traced request counts to locate command phases, not to estimate
  deployed network latency. A retained Team is seeded before each round.
- The Node administration cohort uses a private local management socket
  with a Server connected to isolated PostgreSQL 19. The restored Node
  inventory is mapped to the fixture origin, and only synthetic Nodes
  and attempts are mutated. TLS local requester and shell phase timings
  use a separately generated fixture CA. Approval terminal input is
  supplied by a PTY driver as soon as the corresponding prompt appears.
- The local cohort uses isolated settings and contents with the installed
  CLI. The version path approximates startup plus small output and is an
  upper bound on startup alone. The root and bare groups are validated
  separately from the explicitly requested help. A noninteractive
  refusal is a diagnostic latency, not a successful operation.
- See [fixture instructions](../fixtures/team-node-latency/README.md).
  The raw dump, any output from an actual Team, and SQL plans containing
  private bind values are restricted. Contact the maintainers using this
  record and the checksums for access. The repository contains the
  sanitized sample rows.
