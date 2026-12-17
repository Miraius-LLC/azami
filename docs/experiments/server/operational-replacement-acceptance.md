+++
[[trials]]
date = "2026-12-18"
topic = "server"
trial_kind = "latency"
title = "Observe Member reads during a Server replacement"
status = "On hold"
reason = "One Server-only replacement completed every read. The trial did not exercise writes, Worker-only replacement, or fallback."
revisit_when = "Repeat with paired Server-only and Worker-only windows and compare effects and Receipts by identity."
anchor = "results"

[[trials]]
date = "2026-12-18"
topic = "server"
trial_kind = "diagnosis"
title = "Qualify independent Server and managed Worker replacements"
status = "On hold"
reason = "Cycle 1 had a Worker-window read failure. Cycle 2 had no read failures, with required operational effects and fallback still unobserved."
revisit_when = "Record two complete passing pairs after the Worker-read fix, including both Receipt boundaries and a verified fallback."
anchor = "preregistration"
+++

## Preregistration

This trial supplies evidence for [release criterion 3](../../../TODO.md)
on replacing the Server and the live Worker independently. Follow the
[Server replacement guide](../../operations/server.md#replace-the-server)
and the [managed Worker acceptance requirements](../../../openspec/changes/converge-local-installations/tasks.md#2-stage-2-activation-and-recovery).
Use a dedicated synthetic Team and agent sessions for the measured
workload while normal service continues. The public v0.0.3 release cutover
and its fresh Ledger have a separate
[procedure](../../operations/upgrade-v0-0-3.md).

| Field | Plan |
| --- | --- |
| Sampling and order | Use the next two eligible development integrations. Reserve a third slot if a run is unavailable or misses a required boundary. Each cycle contains a Server-only run and a separate Worker-only run. Alternate their order when the artifact compatibility allows it. Capture every incomplete and failed attempt. |
| Artifacts and conditions | Before each run record Server, CLI, Worker host and Worker child commits and executable or image digests, negotiated protocol, backend and version, migration history status, provider and platform, load, and concurrent activity. Use the same approved Ledger and origin during each pair. Keep published evidence free of deployment addresses, private identifiers, and payloads. |
| TLS | Verify that the CLI and Workers use the intended HTTPS origin and normal deployment trust, without bypassing certificate or name validation. Preserve typed outcomes and build identifiers. A local readiness check does not test this path. |
| Control and timing | Run three parallel authorized Member `team show` loops for 20 seconds before the replacement. Each loop waits 300 ms after the preceding call. Use the same invocation, seat, origin and CLI deadline during the replacement. These are operational A/B observations with steady-state controls. There is no same-build operational A/A comparison. |
| Server-only run | Replace the Server at the same origin. Leave Worker processes and agent sessions running. Record stop request, confirmed old exit, candidate start and ready, first current observation from each Worker where observed, and Receipt convergence. |
| Worker-only run | Keep the Server build and process fixed. Replace one managed delivery child at a time using the owned service's live install path. Keep each host and receipt listener running. Check the host identity, old and new child identities, selected artifact, and verified new admission before advancing to the next Node. Observe a Member seat on each affected Node. A probe in one seat provides end-to-end evidence only for that seat. A bootstrap requiring a full service restart is a separate cohort. |
| Workload | Keep normal CLI reads in flight. For each replacement, exercise a Task assignment, a Progress or Result write, a genuinely pending Task wait, and a real supported agent hook. Allocate distinct operation identities and retain the expected effect per identity. Record the intended boundaries before starting, including a Report or wait outstanding during the switch and a valid Receipt reaching the Worker during the interruption. |

### Observation windows and deadlines

- For the Server-only run, use the stop request as the start and the
  candidate ready marker as the recovery marker. For the Worker-only run,
  use the first child switch start and the final verified switch completion
  after the new generation reopens admission. Retain the start and
  admission markers for every individual child. Keep the existing
  75-second Server probe collection budget and 600-second Worker probe
  collection budget. A budget that ends before the required evidence
  leaves the run unobserved.
- End the command window at the last completion among the first probes
  started at or after the recovery marker in each lane. Require those
  completions within 20 seconds of that marker. Count each replacement
  invocation once if it starts by the end of the window and finishes at
  or after the start, including an invocation already in flight at the
  start or still running at the end. Let those calls finish within their
  own declared deadlines and count timeouts, failures, and ambiguous
  results even if the effect eventually appears. Keep steady-state probe
  results separate. Record cross-machine clock offsets and uncertainty
  when aligning probe and replacement timestamps. If the ordering or
  overlap cannot be verified, mark the required boundary unobserved.
- Finish the pending wait and reconcile the intended effects within
  60 seconds of the recovery marker. Record any outstanding command
  outcome as a failure and any expected effect still absent at that
  deadline as missing. An explicitly failed or timed-out switch is a
  failure. A missing marker or a boundary the workload did not exercise
  is unobserved and cannot count as a passing run.

### Passing a cycle

- Require both operational runs to meet the window and effect deadlines.
  A cycle with control-window failures cannot establish a zero-failure
  baseline. Mark a cycle unobserved when either operational run lacks
  required evidence.
- Match the intended Task, Report, Delivery and Receipt identities to the
  actual effects. Check final Task state, exactly one Report per intended
  write, exactly one native provider input per Delivery, and exactly one
  durable Ledger Receipt per expected hook. Compare the provider and Ledger
  counts separately. A successful read alone provides no evidence of
  write or hook continuity.
- For Server replacement, observe a valid hook while its Worker is
  disconnected from the Server and verify that its Receipt is accepted
  locally and forwarded automatically under the original Command ID.
  For Worker replacement, observe a valid hook while the managed host has
  no active delivery child. Verify the same listener accepted it durably,
  the new generation forwarded it, and no second input resulted. Both
  Receipt boundaries must be observed in their operational runs.
- Keep command failures, missing effects, duplicate effects, and manual
  recovery at zero. Any manual retrigger, re-enrollment, service restart
  during a live child activation, or manual repair of an uncertain write
  fails the corresponding cycle.
- Require at least two complete passing cycles with distinct development
  replacements and verified TLS and fallback evidence. Before switching,
  stage the exact previous Server build if it passes the post-switch
  Ledger checks, or stage an exact roll-forward build that passes the same
  checks if the previous build fails. A third slot can
  replace an unobserved or unavailable run. A failed run remains a
  blocker until its cause is addressed and a fresh passing series is
  recorded. The first reading-only observation below does not count as a
  complete cycle.

### Supplementary activation tests

Record any [deterministic child-absent activation test](../../../openspec/changes/converge-local-installations/tasks.md#3-separate-acceptance-suites)
under a separate supplementary result. It can exercise the Receipt
contract independently. An unobserved operational cycle remains
unobserved even when the supplementary test passes.

### Verify the previous Server on the post-switch Ledger

1. Pin the exact candidate and previous Server build and retain a verified
   pre-switch backup. Confirm that the candidate has no pending migration
   by comparing the full migration history, including versions and
   checksums, with the candidate. Record the relevant readable and active
   Event versions. Follow the
   [Ledger compatibility policy](../../adr/0005-storage-and-speed.md#migrations-and-version-compatibility).
2. Rehearse on an isolated writable restore with the same database engine,
   schema, and relevant Event history. Run the candidate against the
   restore and write the representative operations. Include any new Event
   versions the candidate can activate in the planned deployment.
   In a later qualification, use a fresh consistent copy of the actual
   post-switch Ledger if it contains a state the rehearsal did not cover.
   Keep the copy and credentials private and isolated from live clients.
3. Gracefully stop the candidate and confirm exit. Start the exact previous
   build against the same **post-switch** test database with an isolated
   endpoint. Preserve the migration history, Event records and activation
   state. Confirm readiness, authenticated reading of the same Task,
   Report and Receipt and relevant effects written by the candidate, and
   Worker subscription recovery with current observations and compatible
   test artifacts. Compare the migration history and recorded effects
   again after the fallback starts.
4. Record the tested artifact pair and the coverage of activated Events.
   If the previous build refuses or cannot read those effects, the pair
   has no verified rollback to that build. Qualify a compatible
   roll-forward build on the same copy before relying on recovery. A
   pre-switch backup restores the earlier state and requires a separate
   decision about later accepted writes.

## Conditions

A single development Server replacement on 2026-12-18 used candidate
`df1a89f0` with an existing PostgreSQL Ledger. Preflight selected the
live-backup path and the procedure skipped explicit migration. A verified
live backup completed before stopping the Server. Workers and agent sessions
were left running. An authorized Member seat ran three `team show`
loops. The control window was 20 seconds and the replacement observation
window was 75 seconds. Exact previous and client artifact digests,
machine load, database patch version, cross-machine clock offset, and
proof of production TLS trust were not captured for this baseline.

## Results

| Window or boundary | Observation |
| --- | ---: |
| Steady-state reads | 37 completed, 0 failures, longest 2.541 s |
| Replacement-window reads | 122 completed, 0 failures, longest 3.220 s |
| Stop request to candidate ready | 1.060 s |
| Confirmed old exit to candidate ready | 0.523 s |

The read counts cover their entire probe windows. The stop and ready
intervals come from the Server-side timestamps. This run did not measure
write effects, Receipt continuity, Worker-only replacement, or fallback.
No A/A pair was run. The timing depends on the workload, machines and
connections. The source operator trace is held outside the repository.
For access, contact the Azami maintainers with this record and the
source trace SHA-256
`70e1154990e4c79c37119e945a08ce27eba72f842c7fe2cd1295c282abd23597`.

### Operational cycles 1 and 2

Both pairs took place on 2026-12-18. The Server changes were
`df1a89f0` to `c5663c62` and `c5663c62` to `184b3e46`. The Server
build logs confirmed the candidate identities. Both swaps used the
existing PostgreSQL Ledger, took and checked a live backup before
stopping the Server, and skipped migration after the migration history
comparison. The control and replacement probes were Member
`azami team show --json` calls from one seat in three lanes. See
[shared Member entry](../../../apps/azami/src/formation_entry.rs).
The Worker switches ran sequentially on three Nodes. The switch
procedure checked the same host process, a different delivery child,
the expected binary fingerprint and healthy admission before reporting
success. The Server logged three Worker connections in each Server
replacement and three in each Worker sequence. Per-Node first current
observations and independent reads from all three Nodes were unobserved.
The original traces lack the complete artifact digests, negotiated
protocols, CPU and workload measurements, and cross-machine clock
offsets. There was no operational A/A run.

| Measurement | Cycle 1, `c5663c62` | Cycle 2, `184b3e46` |
| --- | ---: | ---: |
| Server steady-state probe sweep | 48 reads, 0 failures, longest 1.423 s | 54 reads, 0 failures, longest 1.150 s |
| Server replacement probe sweep | 197 reads, 0 failures, longest 3.616 s | 215 reads, 0 failures, longest 2.606 s |
| Server stop request to ready | 1.222 s | 0.892 s |
| Confirmed old Server exit to ready | 0.530 s | 0.477 s |
| Worker probe sweep | 35 reads, 1 failure, longest 1.161 s | 57 reads, 0 failures, longest 1.679 s |
| Worker window from first switch to the last first post-switch completion across lanes | 32 reads, 1 failure | 52 reads, 0 failures |
| Latest first post-switch completion after the final verified switch | 2.248 s | 1.773 s |
| Worker probing before the first switch | 1.231 s | 1.227 s |
| Cycle decision | Fail | Unobserved |

The Server probe sweeps report all calls collected over the 75-second
budget. The Server traces merge the three lanes, and no clock offset
between probes and Server markers was recorded. The exact registered
Server command windows are unobserved. The Worker probe lanes and
switch boundary markers share a clock. The Worker pre-switch sweeps
fell short of the registered 20-second controls. The cycle 1 failure
occurred inside the first child switch and returned
`client_member_credential_rejected` with reason
`member_binding_rejected`. The Worker observation handling was then
corrected in `2edb85ed` and included in cycle 2. The timing results
are specific to the sampled seat, load and connections.

| Required evidence | What the originals establish |
| --- | --- |
| Task, Report, pending wait and native input | Unobserved in both cycles. No expected identities, pending-wait trace, or provider-side input counts were recorded. A read-only Ledger query counted events using the recorded start marker through 60 s after recovery. For cycles 1 and 2 respectively, the Server windows each had 0 assignments and 0 Reports, and the Worker windows each had 1 assignment and 0 Reports. Ledger input admissions and Receipts were 2/2 and 0/0 in the Server windows and 3/2 and 1/1 in the Worker windows. These aggregate events cannot establish expected effects, absence of duplicates, or native input counts. |
| Receipt at each interruption boundary | Unobserved. The Ledger query found no Receipt in those samples whose recorded source timestamp fell between the start and recovery markers. The traces lack a matching hook identity, durable local acceptance while disconnected or childless, and forwarding under the original Command ID. |
| Normal TLS | Partially observed. Both Server containers exposed the HTTPS port and mounted TLS files read-only. The Member probe used the ordinary CLI path and the Server logged Worker connections. Historical client and Worker certificate and hostname verification for the intended origin are unobserved. |
| No manual recovery | Both Server containers report zero restarts and each Worker switch passed its same-host and new-child checks. No manual recovery appears in the operator traces. Manual retrigger, re-enrollment and uncertain-write repair for the intended workload are unobserved because no such workload was tracked. |
| Exact Server fallback | Unobserved. The exact `c5663c62` and `184b3e46` images were still available. The revisions have identical migration files, compatibility policy and Event registry, and the later swap skipped migration. Available archives predate the later Server's readiness. No suitable post-switch restore was available, so the older build was not started for a fallback check. A pre-switch backup and matching migration history do not qualify rollback against later writes. |

The source traces and Worker probe lanes are held outside the repository.
For access, contact the Azami maintainers with this record and the
corresponding SHA-256. Worker lane checksums cover the three files
concatenated in lane order.

| Original | Cycle 1 SHA-256 | Cycle 2 SHA-256 |
| --- | --- | --- |
| Server trace | `97f3cd51a35f02a8603cf162d453e20ef8c4cc77811bf75a99ffe3c91400d9f1` | `621cbff0adffeec182ece5f263cd8d3a954e113ad9105f24db2166500943e20c` |
| Worker trace | `4782a3b68954fc06b53fcf80686b36c4101a8ab5ed62358d2c1a00c2be28515c` | `93e0d3e9c57c8ee6bec3b01b2f9fe6ed2f6bde91f2a957dec264e507dc7e27a7` |
| Worker probe lanes | `49382b7edb926eb4018a11516f680c1802e507b3c0c726a8b3b75ed3a04e5ce4` | `970d8f5a31e3d9aed7aac4c48f38843a5e34c6c94a55779d1137fd63f3521ba7` |

## Decision

Keep criterion 3 open. Cycle 1 failed during Worker replacement.
Cycle 2 completed every sampled Member read, with required operational
boundaries, effects and recovery evidence still unobserved. Neither cycle
counts toward the two complete passing pairs required after the fix.

## Revisit conditions

Start a fresh series on eligible development integrations with the
registered synthetic workload, per-lane controls, synchronized markers,
verified TLS and both hook boundaries. Qualify the exact fallback build
against an isolated post-switch Ledger with the required Event state. If
the old build refuses the copy, qualify a roll-forward build against the
same state.
