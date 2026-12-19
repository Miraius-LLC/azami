## Context

[ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md) governs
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
  [the separate code-enrollment change](../use-code-enrollment-only/tasks.md)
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
[the client Prepare exchange](../../../packages/client/src/formation_entry.rs)
and reaches [the CLI shared dispatcher](../../../apps/azami/src/formation_entry.rs)
or [its standalone paths](../../../apps/azami/src/main.rs). Removing
the standalone RPCs as a group would break independent callers.

On writes, retain the original command ID and actor/intent identity when
reconciling a possibly committed result. A rejected Prepare never
dispatches a mutation. A Report body is read once and reused if the
current execution path needs it. Wait retains its original deadline,
cursor, placement, and target scope across held reads and reconnects.
The post-selection check must still authorize the selected Report
before its body is returned.

### Check for the overview where its data is required (F)

Full status using the overview requires both the existing compatibility
signal and the corresponding response. Apply the rule at the owning read
boundary, covering shared and independent calls that consume the full
overview. In
[the client status read](../../../packages/client/src/lib.rs), the
recipient-only response already has a separate field contract. Preserve
that contract and any narrow identity lookup with no overview consumer.
A current overview can have limited visibility or unavailable
observation. Requiring populated rows or treating a missing overview as
an empty Team would change those meanings.

### Validate supplied seating intent before mutation (G)

Use the version 2 envelope emitted by
[the CLI's seating workflows](../../../apps/cli/src/formation.rs).
Check all callers of the seating mutation, including the picker,
and distinguish routes with no supplied envelope from a supplied
version 1 envelope. Reject version 1 even on a replay attempt at
[the Server entry](../../../apps/server/src/run_commands.rs). Leave
stored digests intact and keep the existing actor and intent checks on
same-ID requests. Normalizing old bytes into a current intent would
change the identity used for replay.

### Match capabilities to native input (H1–H3)

Use the existing Worker negotiation and Subscribe checks for the actual
mode. Verify the advertised capability set separately for each native
input route. Offers, input admission, and fenced reoffer are required
where the route uses them. Recovery, cancellation, and payload-size
handling must have their current capabilities wherever those behaviors
are used. Refuse an unsupported native mode before an offer can lead to
input. A generation or an observation alone never establishes input
authority. A global minimum for all Worker connections would exclude
observation-only or manual connections.

At the [Server Worker boundary](../../../apps/server/src/workers.rs)
and [offer registry](../../../apps/server/src/workers/registry.rs), use
the negotiated generation to reserve and deliver the fenced offer. Keep
the generation check at input admission and keep recovery tied to the
already recorded outcome. A missing capability cannot justify an
unfenced offer or reclassifying a required recovery, cancellation, or
size outcome into a legacy success. Existing destination checks, receipt
correlation and simple deferral remain relevant even with matching peers.

### Keep reader gates and retire only old-reader write substitutions (K)

After H2 and H3, audit the current writers for fenced offers and
deferral in [the Ledger adapter](../../../packages/storage/src/ledger.rs).
Where the only purpose of a downgrade is allowing an old reader to
continue, require the intended event kind/version to be active. Use the
existing reader-gate, deferral, or reoffer path applicable at that
boundary. Never issue input permission for an unrecorded reservation.
Keep simple deferral for current reasons that genuinely use it. Reopen
retained Ledgers on both backends to check decoding of the shapes the
baseline has already written. Retire codecs only in a separate change
with writer and replay evidence.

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
[cutover and rollback procedure](../../../docs/operations/upgrade-v0-0-3.md):
drain the old pair and reconcile outstanding results and Receipts,
preserve its backup, and switch to matching builds with a fresh Ledger.
To roll back, restore the previous build, Ledger, and terminal context
as a pair. Do not reuse the new database with the old Server.
