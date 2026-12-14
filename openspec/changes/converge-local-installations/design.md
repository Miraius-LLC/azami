# Design

## Context

See proposal.md for motivation. These are observed facts at `fc1c309`, not claims that convergence is already implemented:

- `apps/azami/src/worker_service.rs:1193` reconstructs an installation plan from the invocation; `:779` retains saved PATH, but the other reconstructed fields can conflict with saved values. The owned manifest already contains the executable, configuration, working directory, provider socket, and environment.
- `apps/azami/src/worker_service.rs:650` implements explicit restart. `:1066` records startup PID/time and version/commit/source state, not a content identity sufficient to distinguish all same-version builds. Service definitions disable automatic respawn (`worker_service.rs:430`, `worker_service/systemd.rs:191`).
- `apps/worker/src/connection.rs:917` and `:934` drain delivery/receipts and distinguish shutdown from disconnection. This is useful groundwork, not an atomic install safe-point protocol.
- `apps/worker/src/delivery.rs:3053` begins the private hook socket support, including same-user peer verification. Its existing receipt endpoint is not evidence of install control support.
- `apps/cli/src/hook_settings.rs:79` verifies a stable Homebrew executable entry; `:481` installs hook commands. `apps/cli/src/skills/storage.rs:335` and `:464` contain skill ownership/replacement behavior.
- The in-flight `autostart-services` specification promises no restart for identical installation definitions. This proposal refines identity to include the running executable; unchanged executable and settings still do not restart. Reconcile this wording with that capability before archive, without duplicating its service ownership rules.

The supplied self-update research is background evidence. The following decisions are proposed behavior, not measured results. Current source still contains earlier command vocabulary; candidate documentation and acceptance fixtures use first-stage `team` and `task write`. Actual executable compatibility must be tested, not inferred from names or protocol versions.

## Goals / Non-Goals

**Goals:** Separate activation from acquisition, preserve installation intent, and establish an executable compatibility gate. Reuse existing Message/Delivery processing and service ownership. Keep the user workflow on the existing `install` operations.

**Non-Goals:** Downloading or selecting releases; enabling automatic updates now; server replacement; changing provider preference or delivery recovery; changing skills ownership; adopting `brew services`; automatic rollback or a new public control verb. This phase does not run convergence on every CLI invocation.

## Decisions

### 1. Saved configuration is authoritative on repeated installation

Under the existing per-user service lock, reread the owned manifest and service definition before deriving the effective plan. First installation retains current resolution rules. For an existing installation, omitted flags retain every saved field, including PATH, Herdr socket/source, configuration path, executable entry, and working directory. Ambient shell variables do not become overrides. Explicit flags must equal the saved values or return the existing configuration conflict; changing installation intent remains a separate deliberate operation.

The saved executable entry is the activation target. Invoking azami from another checkout does not silently replace that entry. Output identifies both the invoking executable and selected service executable when they differ, so a successful no-op is not mistaken for switching installations. A missing saved entry fails visibly; do not search PATH for a substitute. Edited manifests/definitions and foreign or foreground Workers retain existing refusal behavior. No settings are rewritten just to refresh timestamps.

Alternative rejected: rebuilding defaults from the current shell loses saved intent. Automatically migrating the service to the invoking binary would confuse multiple installations.

### 2. Compare executable content, then verify process identity

Add a versioned private startup identity with an executable SHA-256 fingerprint captured before the Worker admits deliveries, plus a process instance identifier bound to PID/start time and owned service identity. Obtain the fingerprint from the running executable image where the platform supports it; otherwise validate a stable executable file handle and metadata against the launched image, and report unknown on a replacement race. Never reconstruct the old running identity by hashing its path after replacement. Version/commit remain human-readable diagnostics, not equality proof.

The installer fingerprints the saved entry's selected target, verifies it is a usable azami executable, and compares it with the live authenticated Worker identity. Recheck the target before committing the transition and compare the replacement's startup identity afterward. A changed symlink or binary during activation produces a visible mismatch and a retryable reconciliation result, not success. No promise to lock Homebrew's independent package transaction is made.

Preserve old startup-record readability with optional identity fields; absence means unknown, not equal or idle. Keep service manifest schema unchanged where the saved plan is unchanged. New local transition records have an explicit version; reject unsupported formats without discarding them. These records are not Formation ledger events and cannot authorize delivery replay.

Alternative rejected: version strings miss local rebuilds; current path hashes misidentify an already-running old process.

### 3. Worker owns the safe-point decision

Extend local Worker control with typed, versioned prepare/commit/cancel/status messages, carried through the existing private socket boundary while keeping receipt messages backward compatible. This is internal IPC, not a new CLI command or server API. Authenticate the same UID, owned service/process instance, and a single-use transition identifier. Separate control dispatch from hook receipt processing so pausing offers does not pause receipts. The service adapter stays in `apps/azami`; the admission/drain state machine stays in `apps/worker`. Formation domain rules and server delivery recovery remain unchanged.

| State | Behavior |
| --- | --- |
| Running | Admit ordinary work. Identical target returns no-op. |
| Preparing | Atomically close admission under the same synchronization that accepts offers/input work. Finish accepted work and drain its outcome reporting while maintaining the connection lease. |
| Prepared | No admitted input or unrecorded accepted delivery outcome remains. Return a bounded, instance-bound acknowledgement; continue receipt handling. |
| Committed | Consume the matching acknowledgement atomically and initiate graceful self-exit. Never reopen admission after commit. |
| Reconciled | Installer observes old process exit, starts the saved service once, and verifies replacement identity. |

The gate includes queued accepted offers, native provider submissions, input authorization, readiness/recovery checks, capacity responses, and receipt/report writes. An offer concurrent with prepare is either included in the drain or left unaccepted under existing recovery rules. Do not invent proof of non-input to make the drain finish. Receipt absence, timeout, cancelled input, and lost connectivity never authorize resubmission or a Herdr fallback.

Use a 30-second preparation budget consistent with existing service shutdown budgets. On busy/timeout, cancel preparation and resume admission without stopping the process; return a retryable busy result with `worker install` as the next action. An abandoned uncommitted preparation expires. The commit is checked inside the Worker against the still-valid preparation and instance; polling status followed by SIGTERM is explicitly insufficient. A timeout racing commit is resolved by the state machine: either commit was accepted and cannot reopen, or preparation expired and commit is rejected. The installer never force-kills on either path.

After commit, service managers already configured without automatic respawn leave the old service stopped until the installer starts it. Wait for that exact process instance to exit; do not trust PID alone. A replacement start uses the existing manager abstraction and startup wait, not a second direct Worker process. Keep a small atomic private transition record (request, instance, target, phase) under the service lock, written only at phase changes. An installer crash is reconciled by the next `worker install`: inspect the live instance and recorded transition, await a committed exit, or start an owned stopped service. A lost commit response does not justify sending an unrelated stop or launching a parallel Worker.

Late hook receipts require a durable handoff across the socket gap. Reuse the private persistent receipt queue (`apps/worker/src/delivery.rs:3346`) and add a same-user durable hook-side handoff for the socket-unavailable interval. Stage and atomically rename bounded receipt records in the user-owned data directory before reporting hook success; the replacement validates and imports them into the existing queue. Preserve origin and delivery identifiers, reject foreign or malformed records, and use existing receipt idempotency when replaying after a crash. A hook reports success only after durable acceptance; persistence failure remains visible. Drain in-progress writes before exit; a transiently unavailable socket must retain evidence for retry rather than silently discard it. Do not wait for a future agent response as if it were an in-flight provider write: durable delivery correlation and pending receipts must survive process replacement. If that persistence cannot be established, preparation fails closed. This requirement is part of activation, not an optional follow-up.

Alternative rejected: merely invoking existing restart can interrupt input; a status snapshot has an admission race. A background retry daemon would add lifecycle and configuration beyond this step. Busy callers retry the existing install command.

### 4. Failure results remain explicit and bounded

Use typed application errors whose classification supplies error code, retry safety, next commands, and exit status through the existing CLI failure conventions. Distinguish configuration conflict, busy, unsupported safe activation, unknown identity, target changed, and replacement startup failure. Status reports selected/running identity and any incomplete transition; install reports convergence only when verified.

A live older Worker without safe-point control is left running. Do not fall back to SIGTERM, Herdr input, or presumed idle. Existing explicit restart remains a deliberate operator action, not the automatic fallback advertised by installation. If the old process exited but replacement startup fails, preserve configuration and evidence and report stopped/failed state. Do not silently downgrade the package or undo a Homebrew transaction.

### 5. Hooks use verified stable entries; skills remain independent

Reuse and test the existing stable Homebrew path recognition. For direct archives or local builds, preserve a verified invoked absolute entry if it resolves to the current executable; otherwise use the current absolute executable path. This provides stability when users replace files at the same entry, without installing a global shim or taking ownership of PATH. A relocated direct binary requires another `hooks install`; a verified Homebrew bin entry survives Cellar version changes.

Update only entries whose previous generated content is still verifiably owned. Preserve provider-specific socket/home arguments when omitted, just as saved installation intent is preserved; explicit conflicting or edited content receives a conflict, not silent replacement. Maintain current atomic settings update behavior and unrelated user keys. Do not infer ownership solely from a command containing the word azami. If the old representation cannot prove ownership, fail with existing repair guidance rather than erase it.

`worker install`, `hooks install`, and `skills install` remain separate intents. Skills retain their existing revision hash, backup, and edit-conflict rules. No Homebrew formula `post_install`, personal LaunchAgent mutation by Homebrew, or `brew services` ownership transfer is introduced. `brew update` refreshes package metadata; `brew upgrade` may replace the package; repeating azami's install operations reconciles the user-owned integrations afterward. Acquisition stays with the package manager.

### 6. Mixed-version acceptance is a release gate

Let P be the exact previous stable release artifact and N the candidate artifact, identified by version, commit where available, platform, and digest. Execute the full Cartesian product of server, Worker, and CLI in {P,N}: PPP, PPN, PNP, PNN, NPP, NPN, NNP, NNN. Do not substitute a rebuild of current code for P. Run on supported macOS/Linux Worker targets with both Claude Code and Codex integration fixtures. Use disposable homes, databases, provider endpoints, and service-manager test environments, never a developer's active services.

Each row creates a team and task using that row's supported entry points, obtains the actual delivered text, and runs the command from it unchanged against the selected CLI. Candidate-generated guidance uses first-stage `team` and `task write`; old releases retain their actual emitted text. Assert exit status, structured response, intended task/member association, receipt state, and exactly one input. Exercise native provider paths and receipt hooks without changing provider preference to force a pass. Run installed P and N hook commands against both Worker versions, including hooks left installed during package replacement, and verify late receipt recovery. Verify reports reach the coordinator, not merely that a parser accepts their syntax.

Separately exercise P-to-N package replacement and repeated install on both service backends: idle, active input, queued offers, delayed receipts, busy timeout, installer death before/after commit, stale acknowledgement, concurrent installers, target replacement race, and replacement startup failure. Include saved nondefault Herdr/PATH/configuration, same-version different-content builds, unchanged installs, edited hooks/skills, a stable Homebrew-style symlink, and direct executable relocation. Use a race barrier, not wall-clock luck, for commit-versus-expiry coverage.

The matrix must not rewrite emitted commands or install compatibility aliases inside its harness. Any aliases or version-aware rendering needed to pass are product compatibility work in their owning change. Missing baseline assets, unsupported safe activation, skipped required providers/platforms, or failed commands block automatic-update eligibility. Record exact artifacts, commands, results, and explicit skips in release evidence. This gate does not prevent publishing this preparatory install feature with honest limitations; it prevents enabling automatic updates from an incompatible baseline.

## Risks / Trade-offs

- Older baselines lack safe activation → require a documented deliberate transition once; never mark that pair eligible automatically.
- Durable late-receipt handling is broader than a service restart → implement and test it before claiming safe activation; retain existing delivery evidence boundaries.
- Continuous work may exhaust the bounded drain → report busy and keep working; avoid an indefinite install command or hidden scheduled restart.
- Content identity races with package replacement → retain startup evidence, recheck the target, and fail visibly on uncertainty.
- First-stage naming is not yet present in the inspected source → integrate candidate fixtures with that naming change and use the acceptance gate to expose incompatible old emitted commands.

## Migration Plan

1. Implement optional identity records and backward-compatible local control/receipt persistence, then installer convergence. Preserve reading existing manifests and startup records.
2. Reconcile the in-flight service-autostart idempotency language before archiving; keep its existing ownership and explicit restart contracts.
3. Publish convergence documentation and executable acceptance evidence. Do not enable network acquisition or automatic activation in this change.
4. A future automatic-update change may enable only proven compatible stable transitions. RC/develop builds and Homebrew acquisition retain their existing channels.
5. Rolling back the CLI is not permission to roll back stored state or kill a Worker. An older reader that cannot understand new private transition state must fail safely; document cleanup/recovery with the compatible version. Package rollback remains explicit and subject to existing storage compatibility policy.

No runtime acceptance, performance trial, or live installation was executed for this design. All implementation tests below are planned work.
