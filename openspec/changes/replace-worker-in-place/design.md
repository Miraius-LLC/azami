# Design

## Context

[The replacement trial](../../../docs/experiments/worker/in-place-worker-exec.md)
kept the PID, Unix listening socket and lock across exec on both platforms.
The receiver acknowledged all 12 hooks per platform during controlled
300 ms receive pauses. A candidate that exited without recovery lost all
six queued Receipts per platform. This is transport evidence. The trial
did not start a production Worker or verify a window. The
[stop/start trial](../../../docs/experiments/worker/single-process-worker.md)
measured 31.35 MiB managed versus 14.33 MiB standalone Linux PSS and
lost all six Receipts in the standalone replacement gap.

## Goals and scope

One Worker process owns the managed service and Receipt intake on
macOS and Linux. Preserve immediate delivery, automatic reconnection
after network or window interruption, and durable Receipt acceptance
through a cooperative live update. Deliver single-process startup in stage 1 and in-place replacement in stage 2. Deploy both stages together. Use the existing service registration,
Worker enrollment, spool and direct delivery rules. Windows keeps its
foreground Worker. No additional crash-time receiver, supervisor,
daemon, public command, Ledger field, or RPC is proposed.

## Decisions

### 1. One update sequence

| Step | Action | Failure and return path |
| --- | --- | --- |
| 1. Preflight | Keep the old Worker running. Pin and verify candidate and return image in the owned state directory. Extend the existing image probe to parse the saved configuration, load and check the exact origin, trust and enrollment, and start a read-only provider observation with an initial snapshot. Use authenticated negotiation and existing Worker enrollment inspection without a Worker field. Confirm the same Node and required capabilities. An empty valid snapshot suffices when no window is open. | If either image, configuration, enrollment, capabilities, or observation cannot be verified within the existing 12-second startup budget, return the reason and leave the running Worker alone. Route a concurrent refresh to the already-owned activation or report busy. |
| 2. Close new delivery input | Freeze delivery admissions for the old generation while leaving the listener and spool intake active. Use the existing retirement/admission fence and close the local direct dispatcher at its input boundary. The current Server fence for reservation audit does not establish that a direct write has settled. Queued work that has never entered an input operation remains eligible for the Server to re-offer. | If the fence is refused or expires before commit, release only this update's fence and resume the old Worker. A remote outcome which cannot be determined keeps input closed until resolved. |
| 3. Finish what started | Use the existing 26-second delivery drain budget for operations that crossed input admission. Transfer an uncertain input only if the original conversation and reference can be reconciled. If not, leave it pending on the old Worker and defer replacement. Never give it a new first offer in a different conversation. Keep accepting hooks during this wait. Advance to exec at a receipt-listener quiescent point: no accepted connection, incomplete read, pending durable write, or outstanding ACK write crosses the boundary. The ordinary per-hook limits still apply. | If a delivery outcome cannot be handed over safely or the listener cannot reach that quiescent point within the drain budget, abort or resolve the fence before retrying. Do not force close an accepted connection or overwrite a pending outcome to make an update proceed. |
| 4. Replace the image | Save the selected candidate, return image and phase in the existing private activation record. After successful retirement, exec the prechecked image with the same listening socket and open receipt lock. Do not drop the old listener, unlink its socket or provider metadata, or unlock the receipt lock on this path. Stop old accepts only at the final quiescent handoff. | If exec returns an error, the old image still owns the descriptors. Restore its logging and Receipt intake immediately. After either a confirmed Seal or a lost Seal response, never release or reopen the old generation. Restore the old image on a fresh generation, with ordinary reconnection and fresh observations. Release only a confirmed pre-Seal pause. |
| 5. Restore local intake | Capture the inherited descriptors before redirecting streams or ordinary setup. Verify the endpoint and lock refer to the expected owned registration, restore logging, reopen the existing spool, and resume validated intake with current local observation. Start accepting without waiting for a Server connection or unrelated startup work. A locally unresolved session can follow the existing late-evidence path only when that path already applies. | If the new image can handle an early failure, it execs the pinned old image once through the same listener and lock. A failed return attempt stops with a retained activation record. Publish the return-attempt marker before executing it so another failed start cannot loop between images. A crash before fallback closes the only receiver. No claim of durable acceptance covers that crash. |
| 6. Reconnect and reconcile | Use the ordinary authenticated Worker handshake for a fresh generation. Acquire and publish a fresh snapshot before enabling input. Settle saved Receipt evidence before allowing input for the same Delivery ID. Resume existing reconciliation for transferable unknown outcomes by the original Delivery ID, conversation and reference. Unresolved offers stay unconfirmed, without holding up unrelated windows. | An ordinary retryable Server or provider interruption uses existing reconnect behavior. A terminal candidate startup failure before readiness can use the one-shot return path. A retryable outage by itself does not select a different image. |
| 7. Confirm activation | Confirm that local Receipt intake resumed within the existing 900 ms hook budget, as well as the expected active image, a fresh Server generation, an accepted initial observation and delivery readiness. Settle or explicitly hand off every unresolved outcome to the existing reconciliation path before closing the activation record. Report a still-unresolved item as such. Release the superseded executable copy only after actual readiness and recovery state are recorded. | If intake resumes after 900 ms, record a degraded replacement and do not count it as successful, even if it eventually reaches readiness. Other confirmation deadlines leave the update pending or outcome unknown with status available. Reissuing the request inspects the same activation and cannot start another attempt. A recovered old image is reported as restored rather than as a successful update. |

The current [handshake](../../../apps/server/src/workers.rs#L706) opens
and replaces a generation when the request carries Worker data. A probe
must omit it. Reuse
[enrollment inspection](../../../packages/client/src/lib.rs#L1894) for
authenticated, read-only preflight. Preflight neither subscribes to
offers nor publishes observations as the live Worker. The candidate
uses the exact pinned image and saved inputs it checked. The preflight
snapshot is evidence of reachability, with no authority to deliver
after exec. A change in configuration or selected binary between probe
and commit aborts the activation.

A hook connection must either have finished durable intake before exec
or still be in the inherited listener's kernel queue. An accepted
socket is already outside that queue. The old receive loop stops at an
empty accepted set as one serialized action, rather than leaving a
drain wait after pausing accepts. Neither a tick nor a grace sleep is
introduced on the regular delivery path. The 26-second budget governs
old work while intake is open. It never authorizes that much time
without an accepting receiver. The 900 ms hook budget stays unchanged.

### 2. Ownership across exec

| State | Where it lives across replacement |
| --- | --- |
| Listening socket and receipt lock | Transfer both open file descriptions through exec. Reuse the tested safe owned-descriptor transfer. Capture stdin and stdout before normal stream setup, check the expected socket pathname, identity, and owned lock, and restore the normal managed streams before launching provider subprocesses. Preserve the existing same-user checks and endpoint permissions. A resume marker alone cannot authorize adoption. |
| Receipt spool and accepted evidence | Reopen the existing origin- and Node-scoped spool from disk after old handles close, with the same filenames, normal/late classification and Command IDs. The inherited listener lock continues to exclude a competing Worker. The new image performs local provider/peer validation before the existing durable ACK point. An ACKed receipt whose Server reply was lost is retried as evidence, with no provider input. |
| Started or uncertain delivery | Keep authoritative outcomes, Delivery ID, original reference, and window/session association in the existing delivery recovery path. Do not carry an in-memory attempt, queue timer, or receipt watch as proof of an outcome. If the existing recovery contract cannot represent a particular outstanding attempt, the live update waits or is refused. |
| Window observation | Discard in-memory maps and stream subscriptions. Rebuild from the saved provider endpoint. Do not report an empty layout as a window removal on generation change. A provider interruption uses ordinary resubscription. A different window or conversation is checked by the existing delivery contract. |
| Server connection | Drop the old transport, auth channel and timers. Reopen with the same origin and enrolled Node and negotiate a fresh generation. TLS streams, subscriptions, leases and permits do not carry across. |
| Logs and service identity | Keep the same manager registration, PID and saved log paths. Capture inherited descriptors before platform logging setup. On Linux retain the journal stderr sink and restore stdout to the service's journal destination. On macOS reopen the existing startup and rotating log sinks. Flush the old log within the existing bounded shutdown behavior. Make logging setup and backpressure independent from Receipt admission. |
| Image and activation evidence | Reuse the owned activation record and build identity. The live image must have a private, exact return copy before its published install path can change. Keep current plus candidate/return as needed. On success or verified fallback, release the unused image after readiness. An interrupted activation retains the identifiable images and evidence for status and repair. |

In the two Codex cases where the provider reply disappears during an
update, a written prompt can already exist despite the missing reply.
The updater must not return the item as definitely unsent or create a
replacement Delivery. If direct reconciliation can take ownership,
the next generation checks the same thread and original reference through the
existing queue/history rules or matches the saved hook. If the Codex
endpoint is temporarily absent, the existing settlement path must resume
the check when it becomes available, even on the same Worker connection
and with no window change. Never bypass outstanding saved Receipt evidence. If evidence is
still inconclusive, the sender continues to see unknown. If ownership
cannot be proved at the update boundary, leave the old Worker running
and retry the update after reconciliation. This change defines the
handoff and stop condition. The direct-delivery owner defines how an
unknown outcome is resolved, checked again, or shown, including when
resubmission is justified. The updater must not add a parallel retry
policy or durable attempt table.
[Direct delivery contract](../deliver-directly/specs/direct-delivery/spec.md#scenario-a-codex-submission-reply-is-lost),
[Receipt matching after reconnect](../../../apps/server/src/workers.rs#L1841).

### 3. Hard failure leaves an explicit stopped service

Keep current manager behavior. The installed systemd unit has
`Restart=no`; the launchd job has `KeepAlive=false`. A controllable
failure returns to the pinned old executable exactly once. A candidate
that dies or hangs before it can take that path gets a stopped or
failed-to-become-ready status, the last activation phase and the
existing status/restart and log guidance. On a hang, report that the
process still exists with readiness unconfirmed and do not start a
second Worker. When the service is deliberately restarted, reuse the
last verified image if the activation record shows an unconfirmed
candidate, subject to the same ownership checks. Mark that actual image
in status. A manager restart without image selection can relaunch the
same failed binary and hide the fault. This design accepts the rare
non-cooperative crash gap after a verified preflight.

## Migration plan

1. Stage 1 starts the new Worker as a single process using the existing
   login-service definition and foreground connection, local Receipt
   intake and durable spool paths. Apply a saved managed PATH override
   at service startup before provider work so the effective environment
   stays the same. Existing stopped registrations remain stopped on
   install. Stage 2 adds candidate preflight and in-place replacement.
   Deploy both stages together to ordinary managed environments.
2. Convert an existing two-process service through its existing managed restart.
   If install finds a running legacy host with a known build difference,
   display the planned restart instructions without contacting its mutating installer, stopping it
   or starting a replacement. Let input already started settle and let
   accepted Receipts reach durable storage before the operator invokes
   the existing managed restart. Use the same owned registration, Node,
   spool, provider and credentials. Verify the old service has stopped,
   start the selected image with one process, and verify reconnection.
   This planned stop/start has a gap for new hooks. It is a separate
   procedure from migration from v0.0.2 and is not a successful in-place
   update. No compatibility child is built.
3. When the Server and Worker both change, replace the Server first.
   Confirm the old Worker has reconnected and verified the observed
   window and outstanding handoff state on that Server. Then proceed
   with the Worker conversion or replacement. If old/new negotiation or
   handoff state cannot be verified, stop the coordinated sequence
   before replacing the Worker.

### Code and cost estimate

The baseline has 1,874 lines in the managed Worker module and 425 in
the Receipt host module. The estimate includes production lines only
and retains any reused service, socket and logging behavior.

| Final steady layout | Change |
| --- | ---: |
| Parent-child frames, IPC, independent child lifecycle, startup/retirement orchestration superseded by single-process control | −1,250 to −1,550 |
| Parent-owned Receipt claims and forwarding, reuse ordinary durable Receipt intake | −240 to −330 |
| Descriptor transfer, preflight, admission drain and logging adoption | +200 to +350 |
| Pinned return image, activation recovery and status changes | +80 to +150 |
| Estimated net change | −990 to −1,600 |

Record actual addition and deletion counts for each stage. Stop before landing if the supported final form does not remove
more production code than it adds. Crash-time receivers and supervision
are excluded from the estimate and from the chosen deployment path.

## Risks and acceptance

- **Unmeasured Worker startup.** Qualify real macOS and Linux service
  launches with the same build settings, provider activity, pending
  deliveries and spool load as the managed baseline. Use repeated A/A
  and matched A/B cycles. Record the aggregate Worker and temporary
  preflight peak and the steady state. Linux target is around 14.33 MiB
  PSS against the existing 31.35 MiB fixture. macOS must also show a
  lower steady reach in physical footprint, with RSS recorded separately.
- **Receipt gap.** Measure last old accept to first new accept and the
  worst hook-to-durable-ACK interval separately. For cooperative
  activation and one-shot fallback use at least 20 update/fallback
  cycles per platform across idle and loaded windows. Inject hooks
  before the final handoff, while accepts are paused and immediately
  after resume, with accepted-but-unfinished connections explicitly
  covered. An intake reopening after 900 ms is a failed acceptance even if
  all evidence eventually arrives. Require zero missing or duplicate
  Receipts, no input replay
  due to replacement, and every in-contract hook inside 900 ms. Target
  the update hook p95 below 450 ms to leave half the hook budget for
  contention. Report both actual maximum pause and tail timings rather
  than substituting the transport-only millisecond measurements.
- **Delivery and recovery.** Measure real Message, Task and Report
  pickup with a matched steady baseline and immediately after verified
  readiness. Require no regression in p95 beyond repeatable A/A
  variation or increase in lost, duplicate or stranded items. Exercise
  Server and provider disconnects, moved windows, and two Codex
  submissions whose replies disappear. Recovery must proceed without
  reseating or reissuing the body from the update command. Verify both
  an exec error in the old image and a cooperative return, then inject
  abrupt candidate exit and check the specific stopped diagnosis.
