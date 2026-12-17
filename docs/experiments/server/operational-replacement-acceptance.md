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
reason = "Multiple complete operational pairs, Receipt continuity, and a fallback on the post-switch Ledger still need evidence."
revisit_when = "Run up to three integration cycles with the registered workload and verify at least two complete pairs."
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
| Control and timing | Run three parallel authorized Member `team show` loops for 20 seconds before the replacement. Each loop waits 300 ms after the preceding call. Keep the same invocation, seat, origin and CLI deadline through the replacement window and until all loops have recorded a post-ready read. Use 75 seconds for the initial Server observation window. Continue coverage during all Worker activations. Mark missing overlap as unobserved. Record clock offsets if comparing timestamps across machines. These are operational A/B observations with steady-state controls. There is no same-build operational A/A comparison. |
| Server-only run | Replace the Server at the same origin. Leave Worker processes and agent sessions running. Record stop request, confirmed old exit, candidate start and ready, first current observation from each Worker where observed, and Receipt convergence. |
| Worker-only run | Keep the Server build and process fixed. Replace one managed delivery child at a time using the owned service's live install path. Keep each host and receipt listener running. Check the host identity, old and new child identities, selected artifact, and verified new admission before advancing to the next Node. Observe a Member seat on each affected Node. A probe in one seat provides end-to-end evidence only for that seat. A bootstrap requiring a full service restart is a separate cohort. |
| Workload | Keep normal CLI reads in flight. For each replacement, exercise a Task assignment, a Progress or Result write, a genuinely pending Task wait, and a real supported agent hook. Allocate distinct operation identities and retain the expected effect per identity. Record the intended boundaries before starting, including a Report or wait outstanding during the switch and a valid Receipt reaching the Worker during the interruption. |

### Passing a cycle

- Count every CLI failure, timeout or ambiguous result in the accepted
  window, even when a later read finds that its write committed. Record
  ordinary control-window failures separately. A cycle with control
  failures cannot establish a zero-failure baseline.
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
  the new generation forwarded it, and no second input resulted. Use the
  [activation acceptance checks](../../../openspec/changes/converge-local-installations/tasks.md#3-separate-acceptance-suites)
  for a deterministic child-absent boundary if the operational window
  does not capture one. Retain absent or ambiguous observations as such.
- Keep command failures, missing effects, duplicate effects, and manual
  recovery at zero. Any manual retrigger, re-enrollment, service restart
  during a live child activation, or manual repair of an uncertain write
  fails the corresponding cycle.
- Require at least two complete passing cycles with distinct development
  replacements and verified TLS and fallback evidence. A third slot can
  replace an unobserved or unavailable run. A failed run remains a
  blocker until its cause is addressed and a fresh passing series is
  recorded. The first reading-only observation below does not count as a
  complete cycle.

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
Its SHA-256 is
`70e1154990e4c79c37119e945a08ce27eba72f842c7fe2cd1295c282abd23597`.

## Decision

Keep criterion 3 open. The baseline supports continuity of the sampled
Member reads during one Server replacement. Apply the registered
correctness and recovery checks to both replacement paths before closing.

## Revisit conditions

Measure the next eligible development integration using this plan. If the
old build refuses the post-switch Ledger, requalify the exact fallback
artifact and active Event state before repeating the operational pair.
