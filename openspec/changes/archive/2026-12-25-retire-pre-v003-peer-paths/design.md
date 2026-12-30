## Context

[ADR 0013](../../../../docs/adr/0013-fresh-ledger-release-cutover.md) governs
the move to a fresh Ledger with matching builds. Separate the CLI's
choice of peer path, the Server's admission of a native Worker, and the
Ledger writer's choice of event representation. A peer capability tells
the first two boundaries what the peer can do. Event Registry activation
and Reader leases govern the third boundary.

## Goals / Non-Goals

- Remove successful fallback only where matching builds already have a
  current route or an intentional typed refusal.
- Keep authorization, command identity, input fencing, and recovery at
  their existing boundaries. Reuse existing capabilities and failure
  classifications.
- Keep wire identifiers and tombstones, stored event decoders and
  versions, and the baseline migrations. Follow
  [the separate code-enrollment change](../2026-12-30-use-code-enrollment-only/tasks.md)
  for credential and rebind work.

## Decisions

### Select the route before considering peer compatibility (E1–E3)

| Boundary | Covered shared route on Unix | Independent route to preserve |
| --- | --- | --- |
| E1 | Seated Task list and Report read, Team show, and seated Member show/list through Team status. Team list and Member list already require shared entry and retain their current refusals. | Operator Team show/list and Member inspection, current non-Unix supported reads, and distinct reads such as current-seat discovery. |
| E2 | Seated Task create, write, close, and Member cancel, plus seated Team rename and close in the shared dispatcher. Close, Member cancel, and Team mutations already refuse a missing Prepare. | Independent Operator Team mutations and Task cancel, current non-Unix supported commands, and operations outside that dispatcher. |
| E3 | Seated explicit-target and all-open Task wait through prepared wait. | A same-version caller that still uses the standalone reader. Keep that reader until such callers have moved. |

Use the shared Prepare result as the authority for these Unix routes.
Map missing shared support to the existing typed incompatibility at the
affected boundary. An older peer's scope error for all-open wait does
not authorize switching modes. Keep existing authorization and input
failures specific. The fallback at issue begins in
[the client Prepare exchange](../../../../packages/client/src/formation_entry.rs)
and reaches [the CLI shared dispatcher](../../../../apps/azami/src/formation_entry.rs)
or [its standalone paths](../../../../apps/azami/src/main.rs). Removing
the standalone RPCs as a group would break independent callers.

On writes, retain the original command ID and actor/intent identity when
reconciling a possibly committed result. A rejected Prepare never
dispatches a mutation. A Report body is read once and reused if the
current execution path needs it. Wait retains its original deadline,
cursor, placement, and target scope across held reads and reconnects.
The post-selection check must still authorize the selected Report
before its body is returned.

### Check for the overview where its data is required (F)

| Status consumer | Compatibility and response checks |
| --- | --- |
| Independent full status, including Operator and supported non-Unix calls | Require the overview capability from the existing Handshake and the overview field in the status response. |
| Shared full status for a seated Unix caller | Use the existing Prepare/Execute route contract. Require the overview field in the Execute status result for the prepared scope. The shared route carries its own compatibility signal. |
| Recipient-only lookup | Require the recipient field under the existing scope rules. |
| Operator Team name-to-ID lookup | Keep the existing requested-name and returned-ID validation. The overview is unused. |

Keep each check at its consumer or route boundary. The independent
[client status read](../../../../packages/client/src/lib.rs) also serves
narrow requests. The
[shared entry](../../../../apps/server/src/workers/formation_entry.rs) uses
its existing Prepare and Execute exchange without an extra Handshake.
A present overview can describe limited visibility, no current
observation, a stale observation, or a closed Team.

### Validate supplied seating intent before mutation (G)

Use the version 2 seating-plan envelope emitted by
[the CLI's seating workflows](../../../../apps/cli/src/formation.rs).
Check all callers of the seating mutation, including the picker.
Preserve the separate version 3 Role-add envelope and routes without
a supplied envelope. Reject version 1 even on a replay attempt at
[the Server entry](../../../../apps/server/src/run_commands.rs). Leave
stored digests intact and keep the existing actor and intent checks on
same-ID requests. Normalizing old bytes into a current intent would
change the identity used for replay.

### Match capabilities to native input (H1–H3)

Use the existing native-input connect path and advertised capabilities.
The common Subscribe checks the authenticated Node, current generation,
and existing readiness and subscription conditions. It also serves Unix
connections that only forward Receipts, including observation-only and
no-observation connections. Their negotiated observation and heartbeat
remain available. Windows generation-only continues without Subscribe.
The existing wire request is enough to open the common stream.

Before reserving or dispatching native input, check the destination and
the negotiated capabilities for the current generation at the
[Server admission and Bind boundary](../../../../apps/server/src/workers.rs)
and [offer registry](../../../../apps/server/src/workers/registry.rs).
Native input requires offers, input admission, and fenced reoffer
support. A native route that calls Bind also requires Delivery Receipt
capability, which the Bind RPC checks on the current generation.
Recovery, cancellation notices, and payload-size handling check their
own existing capabilities where used. Task reoffers require recovery
capability for both the original Delivery and any successor. Missing support
on one route leaves the common stream and unrelated eligible routes available.

On Server-side incompatibility, keep the existing typed refusal or
reasoned deferral and make no new native reservation or input-capable
offer for that attempt. At the Worker offer boundary, discard a
non-fenced or otherwise ineligible native offer before Bind,
BeginDeliveryInput, or provider dispatch. No new admission is recorded.
Use a distinct fenced handoff action on the wire so the Worker can reject
the historical handoff before requesting Bind. The Server emits the
action after recording the fenced reservation. If the fenced reservation
cannot be recorded, Task creation still leaves a Task for manual work.
Input admission checks the persisted fence under the Ledger writer, and
stored historical offers remain readable. Recovery and valid late Receipt
forwarding remain tied to the original attempt and Receipt ID, including
after a Receipt-only reconnect without native input capability.

### Keep reader gates and retire only old-reader write substitutions (K)

After H2 and H3, audit the current writers for fenced offers and
deferral in [the Ledger adapter](../../../../packages/storage/src/ledger.rs).
Where the only purpose of a downgrade is allowing an old reader to
continue, require the intended event kind/version to be active. Use the
existing reader-gate, deferral, or reoffer path applicable at that
boundary. Never issue input permission for an unrecorded reservation.
Keep simple deferral for current reasons that genuinely use it. Reopen
retained Ledgers on both backends to check decoding of the shapes the
baseline has already written. Retire codecs only in a separate change
with writer and replay evidence.

### Replay the first fresh Ledger without pre-baseline Report and seating codecs (L2)

The December 20, 2026 cutover starts an empty SQLite 0020 or PostgreSQL
0016 Ledger using Server build `5ad5c2d4` or later. No older Event rows
are imported. Preserve that deployment's complete output set. Keep
earlier Ledgers paired with their corresponding build for reading and
rollback, as described in ADR 0013.

Retire the standalone Report v1 envelope, unnamed Team starts
(`run_started` and unnamed `run_started_with_communication`), the
actorless `member_seated` event, standalone acknowledgements, and
standalone handovers. Distinguish a current Member handover from a
standalone handover through its recorded seating actor. Both use the
same Event kind, version, and inner facts. Keep named starts, attributed
seats, Report v2 with its existing facts format and retention behavior,
seating v1 without an intent envelope, seating v3 with a digest, and
Role-add batches. Keep the Delivery forms emitted by the first build,
including unfenced reservations and simpler deferrals.

Start the first build, let it become Ready on the empty target, and stop
it cleanly before starting the candidate against that same Ledger. Reader
registration can permanently activate a kind and version without writing a
corresponding Event. Continue to advertise every pair the first build can
activate, including the unnamed Team start pair. The replay boundary
still rejects retired Event rows. Preserve the reader registration and
activation history across replacement.

Verify both backend replacements with the two actual Server builds,
including enrolled creation, continuation rebind and their recorded
outcomes. Check rejection of the retired and misattributed rows
separately on current baselines. This change requires no migration or changes to
SQLx migration history.

## Risks / Trade-offs

- Some standalone routes still serve current peers. Inventory by
  operation, actor, and platform and exercise them before removing any
  fallback. Keep the current permanent tombstones and temporary
  startup/drain refusal separate.
- Native input and the Ledger reader gate can independently refuse an
  offer. Test peer mismatch and inactive event versions separately.
  Keep manual Task work available and reconcile a late Receipt against
  its existing evidence, including after a Team or Task closes where
  current receipt rules permit it.

## Migration Plan

E1–E3, F, and G can land before deployment. H1–H3 and K are separate
release-candidate decisions. If a retained caller or required test is
unaccounted for, defer the affected bundle and record the reason.
Run the compatibility replacement tests before deleting the
corresponding old-success checks.

Deploy only under the
[cutover and rollback procedure](../../../../docs/operations/upgrade-v0-0-3.md):
drain the old pair and reconcile outstanding results and Receipts,
preserve its backup, and switch to matching builds with a fresh Ledger.
To roll back, restore the previous build, Ledger, and terminal context
as a pair. Do not reuse the new database with the old Server.
