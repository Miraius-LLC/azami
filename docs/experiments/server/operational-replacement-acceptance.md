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
reason = "The December 28 development sweep had one read refusal. Isolated replacement and restore rehearsals have not supplied two complete passing operational pairs."
revisit_when = "Record two complete passing pairs on the fixed build, including a pending wait, both Receipt boundaries, deployment TLS and a verified fallback."
anchor = "preregistration"
+++

## Preregistration

This trial supplies evidence for [release criterion 2](../../roadmap/v0-0-3.md#completion-criteria)
on replacing the Server and the live Worker independently. Follow the
[Server replacement guide](../../operations/server.md#replace-the-server)
and the [managed Worker acceptance requirements](../../../openspec/changes/converge-local-installations/tasks.md#2-stage-2-activation-and-recovery).
Use a dedicated synthetic Team and agent sessions for the measured
workload while normal service continues. The public v0.0.3 release cutover
and its fresh Ledger have a separate
[procedure](../../operations/upgrade-v0-0-3.md).

| Field | Plan |
| --- | --- |
| Sampling and order | Use the next two eligible development integrations. Reserve a third slot if a run is unavailable or misses a required boundary. Each cycle contains a Server-only run and a separate Worker-only run. For the next two integrations, verify the candidate CLI and Worker against the previous Server, replace the CLI and Workers first, then replace the Server with those Workers still running. Capture every incomplete and failed attempt. |
| Artifacts and conditions | Before each run record Server, CLI, Worker host and Worker child commits and executable or image digests, negotiated protocol, backend and version, migration history status, provider and platform, load, and concurrent activity. Use the same approved Ledger and origin during each pair. Keep published evidence free of deployment addresses, private identifiers, and payloads. |
| TLS | Verify that the CLI and Workers use the intended HTTPS origin and normal deployment trust, without bypassing certificate or name validation. Preserve typed outcomes and build identifiers. A local readiness check does not test this path. |
| Control and timing | Obtain a steady-state control and continue authorized Member reads through each replacement and recovery, using the same invocation, seat, origin and command deadline. Keep one observation lane per affected Node. |
| Server-only run | Replace the Server at the same origin. Leave Worker processes and agent sessions running. Record stop request, confirmed old exit, candidate start and ready, first current observation from each Worker where observed, and Receipt convergence. |
| Worker-only run | Keep the Server build and process fixed. Replace one managed delivery child at a time using the owned service's live install path. Keep each host and receipt listener running. Check the host identity, old and new child identities, selected artifact, and verified new admission before advancing to the next Node. Observe a Member seat on each affected Node. A probe in one seat provides end-to-end evidence only for that seat. A bootstrap requiring a full service restart is a separate cohort. |
| Workload | Keep normal CLI reads in flight. For each replacement, exercise a Message, a Task assignment, a Progress or Result write, a genuinely pending Task wait, and a real supported agent hook. Allocate distinct operation identities and retain the expected effect per identity. Record the intended boundaries before starting, including a Report or wait outstanding during the switch and a valid Receipt reaching the Worker during the interruption. |

### Sampling settings

The earlier sampler used three parallel lanes, a 20-second control,
300 ms between calls, collection budgets of 75 seconds for Server
replacement and 600 seconds for Worker replacement, and a 20-second
target for the first post-recovery read. Record the actual sampling
settings and observed durations. These settings can vary with the
runner and the affected Nodes. Keep the ordinary command deadlines and
the effect deadline below.

### Run the synthetic operational workload

The `criterion3-*` names below come from the original trial and its earlier
criterion numbering. Those tools predate the current CLI and Delivery marker.
Before the next cycle, prepare tools for the candidate's `azami config show`,
`azami node show`, and `[azami-delivery:v3 …]` marker, and create the Team from
the lead's own window. Keep the boundaries, counts, and deadlines in this record.

Use a fresh trial identifier of four to twenty lowercase ASCII letters or
digits. Open two unused Herdr agent sessions on the probe Node, with
distinct pane labels and a dedicated Codex home for the receiver. Create
the synthetic Team from the Operator context, using the deployment-local
tools directory:

```sh
"$TOOLS_DIR/criterion3-workload.sh" setup cycle3a probe-lead probe-receiver
```

The command creates `run:criterion3-cycle3a` with the `lead` and
`receiver` seats and the `criterion3-probe` Formation. The workload
validates that immutable Team, its name and Formation before sending
anything. Run capture from the synthetic lead seat. The operator runs the approved replacement separately.
The receiver uses its own dedicated seat to submit the fixed Result
through the command in the delivered Task.

In the dedicated receiver's Codex home, prepare the standard receipt hook
using the existing [hook installation procedure](../../architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
Wrap only that receiver's installed `UserPromptSubmit` command with
`criterion3-workload.sh hook cycle3a --`, preserving the original Azami
executable and its `hook-receipt --worker-socket … --codex-home …`
arguments. Set that command entry's hook timeout to 90 seconds and
approve it through the normal Codex hook controls. Keep the agent
configuration and the private trial state out of the checkout. Launch
both disposable sessions with the probe Node's operational Worker socket
and matching state and data directories. Keep the production hook
settings in place.

Start read capture before the first replacement and keep it running
until both replacement windows have recovered. Prepare one distinct
synthetic Task per window and start a Task wait on that ID before
replacing anything. Verify that the wait remains pending at the boundary
and returns the matching Report after recovery. During each interruption,
send a uniquely marked Message and start one additional Task create.
Record each initial exit and any outcome lookup under the original
Command ID. Preserve the IDs and timing of the receiver's Result, the
provider input, the delivery, the durable local hook entry and the
forwarded Receipt. Keep the original observations for calls or hooks
that fail. A hook invocation count alone cannot establish the number of
native inputs.

For the Server case, count the boundary only when the real hook's local
queue record is observed, its invocation fits between confirmed old exit
and candidate ready after allowing for clock uncertainty, and the original
Receipt identity subsequently appears in the Ledger. For the Worker case,
the receiver is on the first replaced Node. The probe checks the same
managed host and an absent child before and after hook forwarding, the
durable local record, and the matching Ledger Receipt. A gap too short to
witness is unobserved. The probe records the outcome of a normal Member
`team show` over the CLI's resolved HTTPS origin before and after the
switch. This covers the probe's regular certificate and server-name
validation. Collect equivalent trust and connection evidence for the
Workers separately. Retain raw read lanes and collect Member reads from
the other affected Nodes to qualify the whole Worker sequence.

After Server readiness and the probe's writes settle, capture the
post-switch PostgreSQL archive using the existing backup connection.
Use a private directory outside the checkout. Run the restore with the
exact recorded previous Server image and a matching PostgreSQL image
already loaded in a local isolated Docker engine.

```sh
"$TOOLS_DIR/criterion3-fallback.sh" capture cycle3a "$PRIVATE_DIR/post-switch.dump"
"$TOOLS_DIR/criterion3-fallback.sh" verify cycle3a "$POSTGRES_IMAGE"
```

The fallback tool restores the archive into a disposable PostgreSQL
container with networking disabled. The previous Server shares only
that container's loopback namespace. The tool checks readiness and an
authenticated synthetic Team read, and compares the Task, Report and
Receipt counts, migration history and active Event registry of the
restore before and after startup. The capture does not change the live
Ledger. The check covers the old Server's startup and read path.
Worker subscription recovery against the fallback still requires a
separate observation in the isolated environment.

### Observation windows and deadlines

- For the Server-only run, use the stop request as the start and the
  candidate ready marker as the recovery marker. For the Worker-only run,
  use the first child switch start and the final verified switch completion
  after the new generation reopens admission. Retain the start and
  admission markers for every individual child.
- End the command window at the last completion among the first probes
  started at or after the recovery marker in each lane. Count each replacement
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

- Require both operational runs to cover the replacement windows and meet the declared command and effect deadlines.
  A cycle with control-window failures cannot establish a zero-failure
  baseline. Mark a cycle unobserved when either operational run lacks
  required evidence.
- Match the intended Message, Task, Report, Delivery and Receipt identities to the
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
   Agree on access, scope and retention with the owner before taking the
   copy. Restore it under separate credentials in an isolated database
   with no route to live clients or Workers.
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

### Later read-only replacement

On 2026-12-21, a development deployment switched to `d93b459b`. The
Server used a live backup and reported 295 ms from confirmed stop to
readiness. The probe returned exit 0 on all 106 baseline and 375
replacement-window reads. A separate sequential replacement of three
Workers returned exit 0 on all 43 reads. The slowest commands in the
two replacement windows took 1.863 s and 0.706 s respectively.

These traces establish read continuity for those replacements. They do
not establish the Task and Report write outcomes, the two Receipt
boundaries, normal TLS verification, or the exact fallback on a
post-switch copy. Those checks remain unobserved in this run. It does not
count as a passing operational cycle.

### December 28 acceptance check

| Passing condition | Evidence and remaining gap |
| --- | --- |
| Both windows and effect deadlines, with a zero-failure control | The development switch from `fc0c5f28` to `61fe01a23` recorded 69 control reads with zero refusals and 313 replacement-sweep reads with one refusal. The stop request preceded readiness by 3.018 s and confirmed exit preceded readiness by 2.740 s. The refused read took 226 ms and returned `client_unavailable` with `member_observation_unavailable`. The retained sweep does not identify the preregistered end of each lane or establish clock offsets. The local CLI and Worker switch records show adoption in progress on several Nodes. They do not track the required Member read and effect windows for each affected Node. |
| Intended Task, Report, Delivery and Receipt identities, final state, and one native input per Delivery | The original isolated T9 rehearsal with real agents on macOS tracked the Task and hook across each outage. The first Server rehearsal lost the writes started during the outage, and the Worker rehearsal lost its intended Result. Later isolated checks recorded the Message and Task once in the Ledger and in the receiving conversation, and recorded the child-gap Result once with a durable delivery start. The socket timeout follow-up exercised the same Command ID with one Execute and one Report event. Controlled CLI tests on `8721f67e9` returned one Result for both a specific-Task wait and an open-Task wait spanning a simulated observation gap and a Server restart. A pending wait and full provider input counts still need to be tracked in the same operational pair. |
| A hook accepted while the Worker is disconnected, and one accepted by the same listener while the Worker has no child | The real-agent SQLite rehearsal recorded both boundaries, durable local acceptance and one matching receipt event per held hook. In the fixed Worker rehearsal the host and listener identities stayed the same, a new child reached admission and the pending Task and Result were recorded without manually replaying the write. These logs establish the boundaries for their fixture runs. No matching hook evidence was collected in the development switch. |
| Zero command failures, missing or duplicate effects, and manual recovery | The development read refusal and the original rehearsal's lost writes prevent those runs from passing. Later isolated checks exercise the fixes and the corresponding recorded writes without manual retry. A fixed build has not completed the registered operational series. |
| Two distinct passing cycles, verified TLS and an exact fallback | The original SQLite T9 pair verified that `1c061419c` could reopen the archive written by `61fe01a23`, reconnect the Worker and read the candidate Task, Result and Receipt. The separate Ledger-restore rehearsal tested SQLite and PostgreSQL 19 with a backup made after quiescence, a separate restore and an incompatible startup refusal. These establish recovery on the tested data. Neither qualifies the old deployed image against a post-switch copy from today's operational run, and neither makes two complete passing pairs. |

#### PostgreSQL 19 rehearsal for the fixed candidate

A disposable loopback PostgreSQL 19.0 instance keeps the candidate and
fallback databases separate. The real Claude Code and Codex windows use
a local model fixture. The exact build pair is `61fe01a23` and
`8721f67e9`. The Server changes at the original HTTPS origin while the
Worker process and agent windows keep running. The client uses the
candidate build. The fixture loads a private CA, accepts the certificate
on its DNS name and rejects the same listener addressed by IP.

With the old Worker still running, the candidate upgrade rejected both
writes begun during the Server outage with exit 15. The old Worker
returns an empty local target list when its Server connection drops.
The candidate client receives a definitive missing observation before
its Prepare retries can run. The candidate Worker keeps a caller's
local target lookup available during that outage. With that Worker in
place before the Server stop, the original Message and Task calls both
returned success and appeared once in the receiving conversation. There
was one assignment event for the original Task Command ID. The first
runner counted two history rows for that ID because it included the
delivery-deferral row. The repeated run recorded exactly one Message
and one assignment-issued row. The Ledger and conversation checks
also counted one each. The old-Worker contrast finished with exit 1 for the missing writes. The fixed-Worker contrast finished with exit 0. Both kept the Server-outage hook and exercised the fallback against their own post-switch archives.

Restoring the candidate's post-switch archive into an empty PostgreSQL
database let the exact previous Server `61fe01a23` start, reconnect
the existing Worker, and read the same Task, Report and Receipt in the
original authorized seat. The migration history, active Event
registry and audited event counts matched before and after the
fallback in both Worker conditions. This proves the tested artifact
pair can read the candidate's representative effects on the isolated
post-switch state. Versions outside that state are still unqualified. The initial setup attempts exposed a host-port collision
and a TLS control fixture with indistinct certificate subjects. The
corrected fixture used a free loopback port and separate certificate
subjects. The two initialized databases held synthetic data.
Production CA trust and a fallback on a copy from the actual
development switch are outside this isolated run.

The December 28 originals are restricted and available from the
maintainers. Evidence fingerprints identify the recorded inputs without
publishing deployment identifiers or bodies.

| Record | SHA-256 |
| --- | --- |
| Development Server read sweep and switch markers | `c03fc7636bb1b8098f33255176b0b6dc0ff6ee3d73bf40ba253d745756bc60b8` |
| Original isolated Server replacement transcript | `456712c75088f5aad5346e75f00988c6680061e130bfadd39ff1ba024db64169` |
| Original isolated Worker replacement transcript | `dd8f0164c9288f820683b2a826c34913e98c73bdf7ce04faa134a2edb349e02e` |
| Fixed isolated Report during Worker child activation | `7717ae9e7eea85cc49d8e68470963a0b3c137828b912b46a43f1c0e2bca543a5` |
| Quiescent restore against SQLite and PostgreSQL 19 | `69cb87f23c70f866123245d33d9e55256e8336d786d7c697f16fa8c887ee641e` |
| Controlled pending Report wait during a restart | `7b2619f01c5057ca5de258fe4e2f0891ef6ba889619ea7bdb3b4641dee219e2e` |
| PostgreSQL 19 replacement with the old Worker and isolated fallback | `0e9d454541e9bec2fd310a24d87e7f2f8f81faeb700f9d7913e660b9254c913f` |
| PostgreSQL 19 replacement with the fixed Worker and isolated fallback | `364942d56f83e12e6c698b9b92a89d70ec7b4d6d9c7b859b6205ca9f1adeb0f3` |

### Installed Linux and Server rehearsal

The v0.0.3 rehearsal used build
`e388e75d341e5f2d91d2aac5c5d54f79e428a9d7` on a disposable Ubuntu x86-64
VM. Two separate non-root users and Nodes joined each deployment. The
Server ran under a systemd user unit and under Compose, with separate
PostgreSQL 19.0 Ledgers using SCRAM and OS-trusted TLS. Real Claude
terminals used a local model. The SQLite restore used substitutes on Linux.
These results apply to the tested build. The subsequent release candidate
and the managed Worker child-only replacement still need their own evidence.

| Acceptance item | Result on the tested build |
| --- | --- |
| Linux Worker login and cleanup | Met. Without linger, a new Worker started on each of two existing Nodes after relogin. The provider opened afterward and received the original Task once with one start Receipt. After uninstall and revocation, the units, enable links and active registrations were absent. |
| Effective configuration and shutdown | Met. Both deployments used the expected API and health ports. A wrong health port returned exit 4. Both Servers exited 1 with the Ledger unreachable and never reported Ready. The isolated deployments recovered the original requests after shutdown under active Worker connections. |
| Image and direct installation | Met. The digest-pinned Linux amd64 image ran as UID 10001, mounted TOML and TLS files read-only, and used authenticated HTTP/2. Management health was reachable only inside the container. The direct systemd service ran without root and its journal showed the effective overrides. |
| Writes after Server replacement | Met for both deployments. The original Task, Message and Result reconciled by ID. The Task and Message each appeared once in the intended conversation and zero times in the other. The Compose commands reached the CLI while the API listener was absent. The direct fixture observed model dispatch at that boundary. |
| Offline Receipt and previous Worker generation | Open. During the Compose Server outage, the real hook returned a local acknowledgement and the matching start Receipt appeared once after recovery. The previous Worker's input gate was unobserved. |
| PostgreSQL replacement matrix | Open. Separate-Node TLS Server replacement ran on both deployments. The managed-child fixture did not apply to this build, leaving the child-only boundary and loopback HTTP replacement unobserved. |
| Backup and fallback | Open. The PostgreSQL copy preserved the original Command IDs, Task, Result and start Receipt. SQLite `server/restore` passed with the same Task and Result and a passing Team check. The SQLite scene did not compare the original Command ID and Receipt across restore. The first release starts on a fresh Ledger with matching builds under [ADR 0013](../../adr/0013-fresh-ledger-release-cutover.md). |
| Enrollment trust | Linux evidence. OS trust permitted two registrations per deployment. Unknown CA and wrong-name TLS both returned exit 11 and created no registrations. macOS and Windows need their own candidate evidence. |
| Daily enrollment and revocation | Linux evidence. The public enrollment command and removal path ran under the test users. The other-user and stale-credential write cases were outside this rehearsal. |
| Full stop and recovery | Met. Both Workers and the direct Server reached zero service PIDs before backup. With matching builds on the restored PostgreSQL copy, the original Command IDs reconciled and the Task, Result and Receipt were preserved. |

The direct control kept both fixture failures. The first missed the dispatch
boundary because of shell quoting. A later attempt wrote a Result before the
recipient consumed the Task, leaving no start Receipt. The final control
used fresh requests and checked the recipient's transcript and start Receipt
before writing the Result. The Compose hook timing is a single observation.
The later direct checks shared the host with other verification work.

Both Teams were closed, the four local installations were removed, and
active registrations went from two to zero per Server. The VM, containers
and disposable PostgreSQL server were stopped. Both PostgreSQL backups and
the original logs were retained.

| Restricted record | SHA-256 |
| --- | --- |
| Image digest, mounts and health negatives | `e2ecb0f40ac967853ef996732727b9ac5982211fee2d0d1d4fc57bf88ba66e35` |
| Conversation input counts | `cca641f3b7bc3b9bc13cd16625b05787a7d94ef66c754d4edd65e6b531e05610` |
| Compose shutdown and recovery | `28ed36d11d79390c9dcf04428c011ba6659c35e4e52d06a0f7f3b2fc8d28aaa8` |
| Offline hook acknowledgement | `75e247e3c84411bb3869f74e01b8b0cd05a9ae57df59291e643f27ee86735986` |
| PostgreSQL source and restored pre-start projections | `58c81d594cb29dffd841c9060b49429a2997060bae3e683eb4677ca1506bfd8e` |
| SQLite restore scenario | `740425049016fb89346c500691b3860aacfee4cfd8219e6c307648bcb065486e` |
| Revocation and shutdown | `97c593b285c4c46430797b5c395c4fc170da94a49ee2dcecf734175cb1254cf6` |

### Linux follow-up

The Linux follow-up on `b49b7d963` matched the original Command IDs and
Receipt across a same-build SQLite restore. It also verified separate-Node
TLS Server replacement and Worker child-only replacement on PostgreSQL 19
with SCRAM.

The loopback HTTP Server and Worker child-only swaps on `e6013402c`
both passed with live CLI and hook traffic on PostgreSQL 19 with SCRAM.
Each swap preserved the original Report and start Receipt, delivered
one Task and one Message to the intended conversation, and recorded
zero failed commands, duplicate or missing effects, or manual repairs.

Each interruption produced a local hook acknowledgement and one matching
Ledger Receipt. The restricted permit transcripts record the following
counts for input admission during recovery.

| Build | Replacement | Old generation | New generation | SHA-256 |
| --- | --- | ---: | ---: | --- |
| `b49b7d963` | Server | 0 | 1 | `668a3173678a9c8a3dc716b25bc23e69d8e0314a9879eb8d327298280407f554` |
| `b49b7d963` | Worker child | 0 | 1 | `64273dc60bb7229dc07d4718162a7a87a6f7b659dd42d0625d881e816cdb038b` |
| `e6013402c` | HTTP Server | 0 | 1 | `3a1b957a2c27bc6c6675b5b177095fe0c91986071b9b5b2fed6c144dad993ec1` |
| `e6013402c` | HTTP Worker child | 0 | 1 | `fcc3931d747e338eae2cf5584cc603c930315e43073fc4722760acc4c6af4bf3` |

In a separate Linux run on `b49b7d963`, the authorized write reached the
recipient once. A different user without a seat received
`member_selection_no_match` (exit 2). The original seat received
`client_authentication_failed` (exit 12) after credential revocation.
Both failures reported `retry_safe=false` and resulted in zero recipient
inputs, Command results, or Events for the refused writes. The Windows
same-logon control remains open.

| Restricted record | SHA-256 |
| --- | --- |
| Linux refusal trial results | `45ce0301a1893561de503822c1345bf202f23f1c631080164686a2a2a59d231e` |
| Rejected-write counts | `52f96c26a39ed25108a6db43d6e11c6051eba8a498a5baab1891adfa7ac7c262` |

## Decision

Keep [release criterion 2](../../roadmap/v0-0-3.md#completion-criteria) open. The December 28 switch still had a read refusal, and no two complete fixed-build operational pairs were recorded.

Cycle 1 failed during Worker replacement.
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
