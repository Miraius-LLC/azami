# Design

## Context

The Claude Code 2.1.348 fixture in `8ffc59cf` reproduced a foreground
`--resume --fork-session` with a new session ID and a SessionStart
`fork` event while Herdr 0.9.5 still reported the old ID. A separate
background continuation emitted the same source and left a shell in the
foreground. Manual and recovery compaction in the fixture kept the ID.
The cause of the reported Remote Control incident remains unverified.

The Worker and CLI both use the provider observation. In addition,
Herdr's plugin checks the Claude PID registry and socket when choosing
a native route, but compares the registry against an ID read from Herdr.
The CLI's `observe_member_connection` independently uses `host.observe()`
and checks the Claude caller's session against the result.

## Goals / Non-Goals

Use the existing Claude hook and local Worker intake to refresh a
verified foreground observation. Keep Herdr's target and process lookup
in the current adapter. Learning the Claude ID requires no change to
Herdr, and the identity check can use another adapter's equivalent
target-to-foreground proof. Process control, replacement of the pane
provider, and transferring placement automatically are out of scope.

## Decisions

### Feed the existing observation subscription

Install a Claude SessionStart handler for
`startup|resume|clear|compact|fork` beside the current
UserPromptSubmit handler. Reuse the installed hook entry point,
bounded stdin and the existing owner-only Worker Unix socket
(`apps/cli/src/hook_settings.rs`, `apps/azami/src/main.rs`, and
`apps/worker/src/delivery.rs`'s hook intake). Parse SessionStart
separately. Forward only the session ID, source and a candidate target
when available. Target and ID are hints. Ignore unknown sources and
malformed frames. Preserve user hooks and keep timeout or absence of
the Worker from blocking Claude.

Dispatch a separate local frame before Receipt validation. An
accepted hint requests a coalesced refresh using the current
observation subscription and budget. A local acknowledgement means
the hint reached intake. It carries no delivery significance. There
is no Receipt queue entry, admission, ledger write or new Server RPC.

The unmanaged Worker can wake its subscription in-process. In managed
mode the supervisor owns the existing listener and the delivery child
owns observation. Carry only a refresh notification over their
existing private control connection, with no request/reply and no
durable queue. Send it only to an active child whose pinned executable
fingerprint matches the supervisor's own launch image. During
mixed-image activation, child replacement or
dropped notification, rely on the existing initial snapshot and quiet
reconciliation. A late registry update is picked up on that same path.
Keep one refresh pending and leave Receipt settlement independent.

### Derive the ID from the foreground process

Reuse the evidence already collected in
`plugins/herdr/src/observation.rs` and `plugins/herdr/src/worker.rs`.
Extract the registered ID from the bounded PID record after validating
the record as the existing native-route check does. Use a single shared
resolver for observation snapshots and refreshes, native identities and
socket validation. The CLI uses that resolver for the selected target
through its local provider. It needs no query to the Worker and still
checks its caller session and pins the binding during retries.

For a Claude candidate, resolve the exact opaque target to a single
live foreground Claude process. Check the owner and process generation,
derive the effective Claude configuration from that process, and match
its PID registry to its live native socket. Retain the existing
ownership, file-type, size, freshness and path checks. Use the OS socket
peer UID and PID where already available on Linux and macOS to tie the
socket to that process. Recheck the target, process generation and
socket if they can change across the read. An ambiguous foreground,
failed lookup or conflicting evidence cannot establish a binding.

On the hook connection, require the existing local peer UID check. If
using a report as a targeted wake-up, use the kernel peer PID and a
bounded parent-chain check to the same foreground Claude generation.
A shell between the hook runner and Claude is expected. A PID, pane
or claimed parent in the event is never proof. If that association
cannot be established from the platform, ignore the targeted hint and
let normal reconciliation acquire the same live evidence. Even with
verified ancestry, take the observed ID from the native registration.
A duplicate or delayed hook cannot pick the ID or restore the previous
observation. No hook signature or new credential is needed.

The existing local account remains the trust boundary for Claude's
private registry. A process with write access to that registry is
outside the isolation of the hook socket. The lifecycle frame conveys
no authority, including when a foreground Claude child sends it.

### Resolve disagreements in one place

| Evidence at the target | Effective observation |
| --- | --- |
| Foreground proof returns B. The pane provider returns A, B or no Claude ID. | Use B in the existing Claude binding namespace. The provider still supplies the target and applicable display metadata. |
| Foreground proof is missing, ambiguous or conflicting for a Claude candidate. | The Claude identity is unknown. A pane ID, previous cached ID, hook claim or Herdr's ID alone cannot establish a replacement or authorize native input. |
| The provider observation itself lost continuity. | Use the existing incomplete observation and resnapshot path. |
| A non-Claude agent is observed. | Use its existing provider observation. |

Apply the same rule on the initial snapshot, on refresh and at native
input. A validated target hint can trigger a check during startup
before Herdr reports a Claude ID. Refresh the selected or candidate
Claude panes rather than adding an every-pane process scan. For a
CLI-selected pane or a Delivery with a known Claude destination, check
that target even if Herdr has yet to label it Claude. Use the
existing binding representation even though the ID originates locally.
If the verified binding is identical, keep the existing revision
behavior and avoid a synthetic change. If it differs, publish an
ordinary observation update. Keep the native route's last comparison
against the original Delivery destination and keep the existing
admission and Receipt handling.

### Preserve explicit placement recovery

A genuine fork on the same PID can update observation automatically
once verified. Process continuity does not prove that the operator
intended B to inherit access. Preserve the stored A placement and run
the existing authorization against the exact session and placement
revision. Use `rebind-member-session` for a Member and the
`recover-coordinator-seat` design for coordinator recovery, under
their respective confirmation and authority rules. This change
supplies observations to those flows. A missing or stale observation
alone provides no evidence for recovering a seat. Old offers, receipts,
credentials and in-flight CLI calls keep their original binding.

## Risks / Trade-offs

Before implementation treats the local registration as authoritative,
repeat the foreground fork with the native socket enabled and check
that the PID registry changes to the hook's ID and agrees with the
actual peer on supported platforms. The original reproduction
established the hook and Herdr disagreement. If the registry has
not caught up, wait for existing reconciliation. A continuing
disagreement cannot be repaired by trusting the event alone. Also
check a background fork with inherited pane environment and a process
replacement between proof reads. These cases protect against assigning
work to a hidden session or a reused PID.

Use the current snapshot deadline and reconciling cadence. This
narrows the stale-observation window. It supplies no atomic guarantee
between Claude changing its session and receiving native input.
