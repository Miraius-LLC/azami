# Design

## Context

See proposal.md for motivation. These are observed facts at `fc1c309`, not claims that convergence is already implemented:

- `apps/azami/src/worker_service.rs:1193` reconstructs an installation plan from the invocation; `:779` retains saved PATH, but the other reconstructed fields can conflict with saved values. The owned manifest already contains the executable, configuration, working directory, provider socket, and environment.
- `apps/azami/src/worker_service.rs:650` implements explicit restart. `:1066` records startup PID/time and version/commit/source state, not a content identity sufficient to distinguish all same-version builds. Service definitions disable automatic respawn (`worker_service.rs:430`, `worker_service/systemd.rs:191`).
- `apps/worker/src/connection.rs:917` and `:934` drain delivery/receipts and distinguish shutdown from disconnection. This is useful groundwork, not an atomic install safe-point protocol.
- `apps/worker/src/delivery.rs:3053` begins the private hook socket support, including same-user peer verification. Its existing receipt endpoint is not evidence of install control support.
- `apps/cli/src/hook_settings.rs:79` verifies a stable Homebrew executable entry; `:481` installs hook commands. `apps/cli/src/skills/storage.rs:335` and `:464` contain skill ownership/replacement behavior.
- The in-flight `autostart-services` specification promises no restart for identical installation definitions. Its repeat-registration scenarios (lines 26 and 98) report the current state without a restart or live Herdr check. Stage 1 follows that rule for both running and stopped Workers. Stage 2 applies only to a qualified change of executable, or recovery of that change.

The supplied self-update research is background evidence. The following decisions are proposed behavior, not measured results. Current source still contains earlier command vocabulary; candidate documentation and acceptance fixtures use first-stage `team` and `task write`. Actual executable compatibility must be tested, not inferred from names or protocol versions.

## Goals / Non-Goals

**Goals:** Separate activation from acquisition, preserve installation intent, and establish an executable compatibility gate. Reuse existing Message/Delivery processing and service ownership. Keep the user workflow on the existing `install` operations.

**Non-Goals:** Downloading or selecting releases; enabling automatic updates now; server replacement; changing provider preference or delivery recovery; changing skills ownership; adopting `brew services`; automatic rollback or a new public control verb. This phase does not run convergence on every CLI invocation.

## Stage 1: Installation convergence

### 1. Saved configuration is authoritative on repeated installation

Under the existing per-user service lock, reread the owned manifest and service definition before deriving the effective plan. First installation retains current resolution rules. For an existing installation, omitted flags retain every saved field, including PATH, Herdr socket/source, configuration path, executable entry, and working directory. Ambient shell variables do not become overrides. Explicit flags must equal the saved values or return the existing configuration conflict; changing installation intent remains a separate deliberate operation.

The saved executable entry is the activation target. Invoking azami from another checkout does not silently replace that entry. Output identifies both the invoking executable and selected service executable when they differ, so a successful no-op is not mistaken for switching installations. A missing saved entry fails visibly; do not search PATH for a substitute. Edited manifests/definitions and foreign or foreground Workers retain existing refusal behavior. Repeated install reports the saved registration and observed process state without a service start or restart, including when Herdr is unavailable. A stopped registration points to explicit `worker restart`. If the selected build changed, report the selected and running builds using existing status evidence and guide the operator to explicit restart. First registration retains initial activation under the existing service contract.

Alternative rejected: rebuilding defaults from the current shell loses saved intent. Automatically migrating the service to the invoking binary would confuse multiple installations.

### 2. Hooks use verified stable entries; skills remain independent

Reuse and test the existing stable Homebrew path recognition. For direct archives or local builds, preserve a verified invoked absolute entry if it resolves to the current executable; otherwise use the current absolute executable path. This provides stability when users replace files at the same entry, without installing a global shim or taking ownership of PATH. A relocated direct binary requires another `hooks install`; a verified Homebrew bin entry survives Cellar version changes.

Update only entries whose previous generated content is still verifiably owned. Stage 1 reconstructs the expected routed Codex command from the current environment, including the socket selected through `XDG_RUNTIME_DIR` and the effective Codex home (`CODEX_HOME` or the default under `HOME`). If an existing routed command has different arguments, even an unedited entry conflicts and both provider files stay unchanged. Repeat `azami hooks install` in the original hook installation environment to reproduce the saved arguments. Other ownership checks still apply. The ownership marker alone does not establish that an entry was generated by Azami.

When a marked hook names a different prior executable, stage 1 can verify the exact Homebrew launcher path for a supported release. The path written in the hook must be the public `bin/azami` entry under the standard installation prefix for that release and resolve to the expected versioned keg executable. The executable bytes must also match the attested release digest, and the command and route must match exactly. A user-selected copy, symlink, or direct keg path is a conflict even when the file bytes match. The installer checks the evidence offline without running the old target.

Stage 2 will establish independent ownership evidence that binds the saved socket and Codex home to the generated command. This would let a later install reuse omitted routing values across shell environments while preserving ambiguous or edited entries.

`worker install`, `hooks install`, and `skills install` remain separate intents. Skills retain their existing revision hash, backup, and edit-conflict rules. No Homebrew formula `post_install`, personal LaunchAgent mutation by Homebrew, or `brew services` ownership transfer is introduced. `brew update` refreshes package metadata; `brew upgrade` may replace the package; repeating azami's install operations reconciles the user-owned integrations afterward. Acquisition stays with the package manager.

## Stage 2: Worker activation

Ship admission pause, interrupted activation recovery, and receipt continuity together after the separate activation acceptance suite passes. The stage 1 release needs none of the local activation protocol or transition records.

### 3. Compare executable content, then verify process identity

Add a versioned private startup identity with an executable SHA-256 fingerprint captured before the Worker admits deliveries, plus a process instance identifier bound to PID/start time and owned service identity. Obtain the fingerprint from the running executable image where the platform supports it; otherwise validate a stable executable file handle and metadata against the launched image, and report unknown on a replacement race. Never reconstruct the old running identity by hashing its path after replacement. Version/commit remain human-readable diagnostics, not equality proof.

The installer fingerprints the saved entry's selected target, verifies it is a usable azami executable, and compares it with the live authenticated Worker identity. Recheck the target before committing the transition and compare the replacement's startup identity afterward. A changed symlink or binary during activation produces a visible mismatch and a retryable reconciliation result, not success. No promise to lock Homebrew's independent package transaction is made.

Preserve old startup-record readability with optional identity fields; absence means unknown, not equal or idle. Keep service manifest schema unchanged where the saved plan is unchanged. New local transition records have an explicit version; reject unsupported formats without discarding them. These records are not Formation ledger events and cannot authorize delivery replay.

Alternative rejected: version strings miss local rebuilds; current path hashes misidentify an already-running old process.

### 4. Worker owns the safe-point decision

Extend local Worker control with typed, versioned prepare/commit/cancel/status messages, carried through the existing private socket boundary while keeping receipt messages backward compatible. This is internal IPC, not a new CLI command or server API. Authenticate the same UID, owned service/process instance, and a single-use transition identifier. Separate control dispatch from hook receipt processing so pausing offers does not pause receipts. The service adapter stays in `apps/azami`; the admission/drain state machine stays in `apps/worker`. Formation domain rules and server delivery recovery remain unchanged.

| State | Behavior |
| --- | --- |
| Running | Admit ordinary work. Identical target returns no-op. |
| Preparing | Atomically close admission under the same synchronization that accepts offers/input work. Finish accepted work and drain its outcome reporting while maintaining the connection lease. |
| Prepared | No admitted input or unrecorded accepted delivery outcome remains. Return a bounded, instance-bound acknowledgement; continue receipt handling. |
| Committed | Consume the matching acknowledgement atomically and initiate graceful self-exit. Never reopen admission after commit. |
| Reconciled | Installer observes old process exit, starts the saved service once, and verifies replacement identity. |

The gate includes queued accepted offers, native provider submissions, input authorization, readiness/recovery checks, capacity responses, and receipt/report writes. An offer concurrent with prepare is either included in the drain or left unaccepted under existing recovery rules. Do not invent proof of non-input to make the drain finish. Receipt absence, timeout, cancelled input, and lost connectivity never authorize resubmission or a Herdr fallback.

Use a 30-second preparation budget consistent with existing service shutdown budgets. If preparation expires before commit, release the pause, leave the process running, and return a retryable busy result with `worker install` as the next action. An abandoned uncommitted preparation expires. The commit is checked inside the Worker against the still-valid preparation and instance; polling status followed by SIGTERM is explicitly insufficient. A timeout racing commit is resolved by the state machine: either commit was accepted and cannot reopen, or preparation expired and commit is rejected. The installer never force-kills on either path.

### Recover only a stop caused by activation

Keep an atomic private transition record under the service lock. The Worker durably records the matching commit, bound to owned registration, process instance, and target fingerprint, before beginning graceful exit. Recovery requires attributable completion of that exit and evidence that no newer start or explicit service action superseded it. A prepared token, PID absence, or installer intent alone cannot establish that the transition stopped the Worker.

Explicit restart and uninstall use the same lock and invalidate pending recovery authority before performing their actions. If manager state or process evidence cannot distinguish an external stop or a replacement that ran and was later stopped, report stopped and give explicit restart guidance. Consume automatic recovery authority durably before dispatching replacement startup. If the installer dies at that boundary, inspect the manager and startup identity without dispatching a second start for an ambiguous outcome. Before that boundary, a verified unfinished switch can resume once, after rechecking the target and receipt gate. Close the transition after verified startup. A stale record cannot wake a deliberately stopped Worker.

### Preserve receipts from the executable the provider can actually invoke

At v0.0.2, `apps/worker/src/delivery.rs:2982` retries a refused connection only if a socket entry exists. The test at `:3756` confirms an initially absent socket returns without waiting. A later listener cannot recover evidence that this hook already dropped. A candidate-side spool therefore covers only hooks that actually write to it.

Determine the effective hook executables before preparing a switch. A previous hook command can still run the previous binary through an absolute versioned path, a direct installation left on disk, or a provider session retaining its loaded command. A previously configured stable path can instead resolve to the candidate executable after package replacement. Treat retained and current commands separately from the binary each resolves to. A settings rewrite or successful steady-state hook invocation is insufficient evidence that running provider sessions stopped using the old executable.

For compatible hook executables, reuse the persistent receipt queue (`apps/worker/src/delivery.rs:3346`). Add a bounded, same-user durable handoff for a missing socket, staging and atomically publishing validated receipt records before acknowledging success. Import into the existing queue with origin, delivery correlation, and idempotency intact. Keep receipt handling live while draining and verify the handoff through exit and replacement startup. Do not wait for future agent responses as if they were in-flight input writes.

Before closing admission, require evidence that every effective hook can use the durable handoff or has another tested continuity mechanism that covers the whole interval, including stalled startup. Revalidate before commit and recovery. If a live session's hook executable is uncertain or v0.0.2 can still run across a socket gap, keep the old Worker running and report the blocker, with guidance to reconcile hooks and verify the active session before retrying. This design supplies no compatibility mechanism for a retained v0.0.2 executable during an absent socket. Such a combination stays blocked.

Alternative rejected: merely invoking existing restart can interrupt input; a status snapshot has an admission race. A background retry daemon would add lifecycle and configuration beyond this step. Busy callers retry the existing install command.

### 5. Failure results remain explicit and bounded

Use typed application errors whose classification supplies error code, retry safety, next commands, and exit status through the existing CLI failure conventions. Distinguish configuration conflict, busy, unsupported safe activation, unknown identity, target changed, and replacement startup failure. Status reports selected/running identity and any incomplete transition; install reports convergence only when verified.

A live older Worker without safe-point control is left running. Do not fall back to SIGTERM, Herdr input, or presumed idle. Existing explicit restart remains a deliberate operator action, not the automatic fallback advertised by installation. If the old process exited but replacement startup fails, preserve configuration and evidence and report stopped/failed state. Do not silently downgrade the package or undo a Homebrew transaction.

## Acceptance suites and release gate

### Steady-state mixed-version acceptance

Use exact previous stable (P) and candidate (N) artifacts with recorded versions and digests. Exercise the eight server/Worker/CLI combinations on supported macOS and Linux targets with Claude Code and Codex fixtures. Run actual delivered text unchanged and verify one input, task and member association, receipts, and the report reaching the coordinator. Use `team` and `task write` in candidate guidance and retain the previous release's emitted text.

With the Worker already listening, run the actual P and N hook executables against both Worker versions. Include a retained P command that still invokes P and the same stable entry resolving to N after package replacement. Record both the stored command and effective executable. Use disposable homes, databases, provider endpoints and service managers.

### Stage 2 activation acceptance

Use a deterministic barrier after the old socket stops accepting and before the new listener is ready. Emit receipts through each relevant effective executable, including a retained P executable from a versioned path or a cached provider command, a previous command through a replaced stable entry, and an N hook. Prove durable retention and delivery for eligible combinations, including delayed replacement startup and replay. For a retained v0.0.2 executable with an absent socket, demonstrate the loss behavior in isolation and verify the installer refuses the switch before stopping the old Worker. Do not substitute N for P in the retained-hook test.

Test a committed transition interrupted after verified exit and before dispatching startup. Repeat install and verify exactly one replacement. In a separate fixture, stop the Worker deliberately and repeat install, with and without stale transition evidence. Verify it remains stopped with explicit restart guidance. Also cover an operator action superseding the transition, ambiguous startup dispatch, busy timeout, admission racing prepare, commit racing expiry, and replacement startup failure on both service backends.

The matrix must not rewrite emitted commands or install compatibility aliases inside its harness. Any aliases or version-aware rendering needed to pass are product compatibility work in their owning change. Missing baseline assets, unsupported safe activation, skipped required providers/platforms, or failed commands block automatic-update eligibility. Record exact artifacts, commands, results, and explicit skips in release evidence. This gate does not prevent publishing this preparatory install feature with honest limitations; it prevents enabling automatic updates from an incompatible baseline.

## Risks / Trade-offs

- Older baselines lack safe activation → require a documented deliberate transition once; never mark that pair eligible automatically.
- Durable late-receipt handling is broader than a service restart → implement and test it before claiming safe activation; retain existing delivery evidence boundaries.
- Continuous work may exhaust the bounded drain → report busy and keep working; avoid an indefinite install command or hidden scheduled restart.
- Content identity races with package replacement → retain startup evidence, recheck the target, and fail visibly on uncertainty.
- First-stage naming is not yet present in the inspected source → integrate candidate fixtures with that naming change and use the acceptance gate to expose incompatible old emitted commands.

## Migration Plan

1. Ship stage 1 with saved-plan and stopped-state behavior, owned hook convergence, and existing explicit skill installation. Preserve the service-autostart registration and restart contracts.
2. Build and verify stage 2 as a separate release step. Preserve existing manifests and startup readers. Validate the admission, recovery, and receipt changes together before enabling qualified activation through install.
3. Record steady-state and activation acceptance separately. Unsupported older baselines require a documented deliberate transition.
4. A future automatic-update change may enable only proven compatible stable transitions. RC/develop builds and Homebrew acquisition retain their existing channels.
5. Rolling back the CLI is not permission to roll back stored state or kill a Worker. An older reader that cannot understand new private transition state must fail safely; document cleanup/recovery with the compatible version. Package rollback remains explicit and subject to existing storage compatibility policy.

No runtime acceptance, performance trial, or live installation was executed for this design. All implementation tests below are planned work.
