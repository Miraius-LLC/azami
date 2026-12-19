# Design

## Context

The first fresh-Ledger deployment uses Server build `5ad5c2d4`. Its Ledger can
then be reopened by later builds after the normal backup and replacement
checks. The terminal artifacts have their own lifetimes. A DB cutover can
leave agent transcripts, a receipt spool, a pinned delivery child, a
registered launcher, and global configuration on the same machine.

## Goals / Non-Goals

Retire each obsolete success path after owners can settle its outstanding
work and prove the supported path. Keep existing installers, diagnostics,
protected files, and the ordinary update and rollback workflow. This
change adds no probe to normal commands, no automatic deletion, and no
Server or Ledger migration.

## Decisions

### Order of deployment

Use the [endpoint inspection](../../../docs/operations/inspect-endpoints-after-cutover.md)
after the fresh-Ledger cutover. The earlier reconciliation step in the
[upgrade guide](../../../docs/operations/upgrade-v0-0-3.md#2-resolve-old-operations-before-changing-the-cli)
still runs before the old Server stops. Settle uncertain input and spooled
Receipts using the original scope, build, and Command ID. If they cannot
be resolved, keep the old pair and evidence available for approved
recovery, and defer the affected removal. Never forward old evidence to
the fresh Ledger or infer non-submission from an empty spool.

- **M4 before M2 in deployment.** For a retired definition that needs its
  originating build, stop its automatic launcher, confirm it cannot
  respawn, and repair it with the existing installer and matching old
  executable. Keep the existing one-time restart for an owned supported
  single-process registration and live replacement for a supported
  managed registration. Use the running stable-host acceptance below
  before either removal affects the supported update or rollback path.
- **M3 before M1 in deployment.** Converge verified hooks while the
  matching build still understands their old execution path. Drain or
  close native sessions whose in-memory hooks can still produce old
  evidence. M3 may land independently for an obsolete entry point once
  the current and rollback path are proven. Deploy M1 when the old
  deliveries are reconciled and old hooks cannot emit further Receipts.
  Archived transcripts may remain.
- **O independently.** Convert applicable global files while the old
  reader still works, then compare effective settings privately. Deploy
  the refusal only after the selected files and settings are verified.
  Keep code-only enrollment settings in the protected deployment file
  per the existing upgrade guide.

### M1 — Delivery marker framing

[DeliveryFrame](../../../packages/message/src/lib.rs) currently reads
v1, v2 and v3. The [Worker](../../../apps/worker/src/delivery.rs) creates
a compact token for its v2 frame and retains that text when native
binding does not register the v3 short reference. v2 is a supported
variant today, even on the same binary. Remove v1 success when its drain
condition is met. Any later v2 retirement requires first eliminating all
supported producer branches and proving the v3 result in their place.

Keep recognition of the generic marker prefix so a retired, malformed
or unknown frame cannot fall through as an ordinary prompt or bind to
another Delivery. Preserve native session matching, admission fencing,
exact-ID recovery, late Receipts, and duplicate prevention. Exercise
successful v3, successful v2 without short-reference registration, and
an old terminal prompt that causes zero new input, claims, or Receipts.
Continue accepting durable evidence saved by current code.

### M2 — Managed delivery child protocol

[The managed Worker](../../../apps/azami/src/managed_worker.rs) currently
negotiates child v1 (including the missing environment selection), v2
and v3. Child version, host control version and installed package version
are distinct. Retire only child negotiation once the supported
replacement matrix allows it. Preserve the host's control protocol,
listener and lock, pinned child recovery, activation record, and queued
ordinary and late Receipts. A stable host can serve a different supported
build of its child.

For both M2 and M4, start with the immediately preceding supported
stable release's managed host and child actually running. Keep that host
and its listener open, live-replace the child with the candidate, and
send ordinary and late Receipts through the same listener. Then use the
supported rollback to the stable child on that host and verify both
Receipt classes again. Keep the host identity and listener ownership
through both transitions. Hold the affected retirement until the
stable-host → candidate-child → stable-child matrix passes using v3 in
both directions. Verify that unsupported
negotiation keeps the old child or fails before opening another delivery
connection. Demonstrate forwarding after restart and that late evidence
is neither lost nor submitted by a child that cannot check admission.

### M3 — Hook execution and intake

Separate [hook ownership](../../../apps/cli/src/hook_settings.rs) from
[receipt intake](../../../apps/worker/src/receipt_host.rs). Keep verified
v0.0.2 fingerprints for migration and uninstall, the current ownership
marker, and the warning without edits for unfamiliar hooks. Keep provider
settings which Azami does not own, atomic writes and current per-file
conflict handling.

The current hooks still share the receipt JSON intake and durable
`saved` ACK even where the host describes the path as legacy. The
current prompt-use ACK is a separate contract. Keep any shape or ACK
used by either current provider, the managed host, or a supported
rollback build. Both installed providers still invoke the `hook-receipt`
entry point. Remove only an independently identified obsolete entry
point or wire form after asserting current producers no longer send it.
If there is no such form, leave that portion out of M3. Exercise both
providers, routed Codex homes, loss of ACK after durable save, spool
reopen and forwarding with the original ID, and a second install with
the same build. Preserve old fingerprints for safe uninstall tests.

### M4 — Service definitions

[Worker service ownership](../../../apps/azami/src/worker_service.rs)
compares the manager's registration and the owned definition. Keep
explicit endpoint and configuration selection, status and restart, and
launchd and systemd refusal to overwrite unknown definitions. Retire
obsolete launch forms only after verified repair. Keep a typed
diagnostic and the matching old executable's stop/uninstall path for an
installed definition the current installer cannot safely claim. Validate
a retired definition requiring the originating build, an owned
single-process registration using its existing restart, an unowned
override, and current managed live update and unchanged reinstallation
on both managers. An inactive or
unavailable manager is a separate outcome from a missing service.

### O — Global TOML

[The shared config loader](../../../packages/config/src/lib.rs) has
two legacy paths. Server startup and migration read system and user
files through the global Server parser; CLI user loading can treat
legacy server-only content as an empty layer. Replace both exceptions
with the existing typed missing-version diagnostic and migration
guidance. Keep missing optional files, the versioned global envelope,
and the separate explicit deployment file selected by the existing
precedence rules. A missing version in a present file must fail before a
fallback could select another origin or database. Verify the CLI,
a Worker using only its saved origin, and Server startup and explicit
migration with conflicting system, user and deployment files. Compare
the effective targets before and after conversion with the actual
launch arguments, environment and working directory, keeping resolved
values private. Keep [the migration
guide](../../../docs/configuration.md#migrate-unversioned-global-toml)
available after refusal is implemented. Reconcile this delta with
[the shared config change](../add-shared-config/) when those requirements
are archived.

### Event Registry boundary

[Server startup](../../../apps/server/src/lib.rs) registers a reader before
Ready. [The registry](../../../packages/storage/src/ledger/event_registry.rs)
persists supported pairs in `azami_ledger_active_events` independent of
Event rows. Retiring a reader does not clear the activated set. This is why
the first deployment's `run_started_with_communication` v1 advertisement
stays even though the retired saved row shape is rejected. The
`managed_restart_holds` reader capability also stays. M1 through M4
change terminal, local socket, or supervisor behavior. O changes config
admission before the Server opens storage. None requires a new Ledger
capability, changing an existing advertisement, or editing persisted
rows. Ordinary managed restart and Receipt forwarding still use the
existing Server contract.

Keep the [actual first-deployment Server replacement
tests](../../../apps/azami/tests/shared_entry_compat.rs) on SQLite and
PostgreSQL. They compare the old activation set and candidate admission
using the same Ledger. Run them before shipping the combined removals,
along with the current Receipt and managed-restart tests. A future need
to alter any registered pair requires its own Server compatibility
decision and cannot be inferred from the endpoint drain.

## Risks / Trade-offs

A file's existence alone establishes neither pending work nor a running
process. An unknown owner, inaccessible manager, incomplete transcript
scope or unresolved receipt stops that endpoint's affected removal.
Current markers and ACKs can resemble old ones. Classify by producer,
form, and ownership. Retaining the supported forms avoids forcing a new
local protocol solely for cleanup.
