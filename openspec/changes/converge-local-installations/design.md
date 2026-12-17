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

Under the existing per-user service lock, reread the owned manifest and service definition before deriving the effective plan. First installation retains current resolution rules. For an existing installation, omitted flags retain the saved Herdr socket/source, configuration path, executable entry, and working directory. Only PATH is refreshed from the invoking environment under the service-autostart contract. The existing Worker retains its running environment until its next start. Explicit flags must equal the saved values or return the existing configuration conflict; changing installation intent remains a separate deliberate operation.

The saved executable entry is the activation target. Invoking azami from another checkout does not silently replace that entry. Output identifies both the invoking executable and selected service executable when they differ, so a successful no-op is not mistaken for switching installations. A missing saved entry fails visibly; do not search PATH for a substitute. Edited manifests/definitions and foreign or foreground Workers retain existing refusal behavior. Repeated install with unchanged PATH reports the saved registration and observed process state without a service start or restart, including when Herdr is unavailable. A stopped registration points to explicit `worker restart`. If the selected build changed, report the selected and running builds using existing status evidence and guide the operator to explicit restart. First registration retains initial activation under the existing service contract.

Alternative rejected: rebuilding defaults from the current shell loses saved intent. Automatically migrating the service to the invoking binary would confuse multiple installations.

### 2. Hooks use verified stable entries; skills remain independent

Reuse and test the existing stable Homebrew path recognition. For direct archives or local builds, preserve a verified invoked absolute entry if it resolves to the current executable; otherwise use the current absolute executable path. This provides stability when users replace files at the same entry, without installing a global shim or taking ownership of PATH. A relocated direct binary requires another `hooks install`; a verified Homebrew bin entry survives Cellar version changes.

Update only entries whose previous generated content is still verifiably owned. Stage 1 reconstructs the expected routed Codex command from the current environment, including the socket selected through `XDG_RUNTIME_DIR` and the effective Codex home (`CODEX_HOME` or the default under `HOME`). If an existing routed command has different arguments, even an unedited entry conflicts and both provider files stay unchanged. Repeat `azami hooks install` in the original hook installation environment to reproduce the saved arguments. Other ownership checks still apply. The ownership marker alone does not establish that an entry was generated by Azami.

When a marked hook names a different prior executable, stage 1 can verify the exact Homebrew launcher path for a supported release. The path written in the hook must be the public `bin/azami` entry under the standard installation prefix for that release and resolve to the expected versioned keg executable. The executable bytes must also match the attested release digest, and the command and route must match exactly. A user-selected copy, symlink, or direct keg path is a conflict even when the file bytes match. The installer checks the evidence offline without running the old target.

The separate `preserve-codex-hook-routing` change owns the saved-route evidence and publication recovery. It binds the saved socket and Codex home to the generated command so a later install can reuse omitted routing values across shell environments while preserving ambiguous or edited entries. Worker activation does not depend on it.

`worker install`, `hooks install`, and `skills install` remain separate intents. Skills retain their existing revision hash, backup, and edit-conflict rules. No Homebrew formula `post_install`, personal LaunchAgent mutation by Homebrew, or `brew services` ownership transfer is introduced. `brew update` refreshes package metadata; `brew upgrade` may replace the package; repeating azami's install operations reconciles the user-owned integrations afterward. Acquisition stays with the package manager.

## Stage 2: Worker activation

Keep this stage in the existing change. Stage 1 is already integrated and its
completed tasks remain closed. Stage 2 extends the same repeat-install contract
and has its own acceptance gate.

### Lifetime of the managed service

For an activation-capable registration, the existing user service runs a local
host process. The host owns the existing hook socket, provider socket discovery
metadata, receipt store lock, and one delivery Worker child. The child owns the
server connection, heartbeat, observations, provider input and receipt
forwarding. The host accepts and saves receipts independently of the child.
There is one OS registration and one input-capable child at a time. A qualified
repeat install switches the child while the host, socket and saved settings
stay in place. It does not restart the job or add a public command. A host
process can stay on an older compatible internal contract while children
advance. A target requiring a host upgrade is ineligible for this path.

Retain the pathname and wire contract of the legacy hook listener. Use a
separate same-user private control socket for install control so an older
hook's bytes cannot be interpreted as a command. Authenticate the caller and
bind control to the saved registration, host instance and child instance.
Use the existing per-user service lock for installer and manager operations.
The host serializes transitions independently of the caller's lifetime.

First installation can start the new host. An existing running Worker that
owns its own listener and lacks this contract remains running. An explicit
operator restart can adopt the host through the existing service operation
after the old managed process has exited. This bootstrap may have a socket
gap. Existing hook files and provider sessions need no adjustment when their
address and wire version are preserved. There is no automatic bootstrap
for a baseline that cannot drain and keep the listener live. Keep package
acquisition, changes to saved intent, and host replacement outside this
activation contract.

### Target identity and readiness

The saved executable entry selects the target. Compare a startup content
fingerprint with the selected executable rather than hashing the old path
after a package replacement. Bind identity to the running image or a
verified launch handle, registration and fresh process instance. Fail closed
where executable identity cannot be established. Version and commit are
diagnostics. A matching child returns without a pause. Validate target
availability, internal host/child protocol range, receipt format compatibility
and saved origin/Node before preparing. Recheck the target before commit and
before spawning. Verify the child image and protocol while its admission is
closed. A moving symlink can cause explicit refusal or failed activation.
The installer has no lock on an independent Homebrew transaction.

### Close admission and finish accepted work

| Phase | Owner and condition |
| --- | --- |
| Running | The child admits offers. The host owns the hook listener. |
| Preparing | The child closes admission atomically with ownership of each offer. The old connection and lease remain live while accepted work drains. |
| Prepared | All accepted input, capacity responses, and outcome writes are resolved. Receipt forwarding can stop only after outstanding evidence is safely represented in the host store. The host returns a short-lived, single-use acknowledgement bound to the child and target. |
| Committed | The host persists the matching transition before instructing the old child to exit. The old admission gate stays closed. The host observes that exact child exit. |
| Starting | The host dispatches one child for the transition. Its gate stays closed until the readiness conditions below hold. |
| Complete | The host opens the new gate and reports verified activation. The receipt listener has remained available throughout. |

At the admission boundary count queued offers, provider submission and input
authorization, readiness or uncertain-input recovery checks, capacity
responses, and the corresponding report or Receipt writes. An offer read but
not admitted creates no input or synthetic deferral. A pending provider input
or unresolved input outcome prevents preparation. A late hook from an already
submitted prompt is handled through the receipt listener, independently of
input admission. Missing evidence never authorizes replay or another route.

#### Prove that retiring the generation preserves pending offers

Local queue emptiness cannot account for an offer in transit. Require a
generation-scoped quiescence barrier on the existing authenticated Worker
transport. This requires an additive negotiated control exchange. It does not
add a public command or a new Ledger Event. The server serializes stopping
new reservations for the retiring Node/generation with outstanding
reservation publication and the final ordered barrier. The child accounts for
all offers up to that barrier while heartbeats and report RPCs stay live.
Reservations targeting the paused generation must be held for a new eligible
generation or reach an ordinary explicit durable outcome. They cannot vanish
in an unsent stream buffer. While preparing, expiry or confirmed cancellation
releases the reservation pause under the same generation. An expired
generation cannot resume.

An outstanding unaccepted offer qualifies for reoffer only when its actual
Ledger reservation is a fenced offer, the negotiated recovery path is
available, and the fenced-offer Event kind is active. A supporting peer
advertisement is insufficient. Storage can fall back to an unfenced
`ReserveDeliveryOffer` when the Event kind is unavailable
(`packages/storage/src/ledger.rs:2413`). The barrier accounts for the actual
committed reservations and their outcomes. If any unaccounted or unfenced
offer remains, or the barrier cannot be negotiated or verified, refuse
activation before stopping. A confirmed terminal outcome is surfaced normally
and need not be reoffered. The barrier is scoped to the authenticated
connection generation and cannot authorize another generation.

Existing recovery is conditional. A new subscription on the same Node can
reoffer the same Delivery in a different eligible generation only while the
Task is open, its generation and seat binding still match, no input was
admitted, no receipt or deferral was recorded, and input was not abandoned.
A successor also needs the existing recovery admission checks
(`docs/adr/0004-delivery-and-state.md:79`, `domain/formation/src/run.rs:844`).
Verify the destination again before reoffer. A Task ending or seat changing
during replacement follows the existing terminal or uncertain state. Report
that outcome through existing reads and never synthesize deferral, input
or a success claim for that Delivery. If recovery support disappears after
commit, keep new admission closed and surface the blocked activation.

#### Commit and readiness

Use the existing 30-second shutdown scale as a preparation budget. Before
commit, expiry or cancellation resumes the old child only after the server
confirms the pause was released on its current generation, or normal
reconnection obtains a fresh generation. A disconnect before commit
invalidates the acknowledgement. Reconnect with normal delivery rules and
require a fresh prepare. Atomically consume the short-lived acknowledgement
and record commit only for the matching, sealed generation and closed child
gate. If a server disconnect races local commit, a verified sealed barrier
and the child's matching retirement confirmation can still support exit.
Without both, hold admission closed and report an interrupted activation.
Query the same transition or re-establish proof without launching a
replacement. Never interpret a lost control response as permission to resume,
repeat commit against another generation, or stop a different child.

After a proven exit, the replacement starts with admission closed. Verify
image and process identity, the same authenticated origin/Node, a new live
generation with the required reservation and recovery capability, a usable
subscription, and fresh observations sufficient for the normal checks on each
offer. Verify the receipt claim interface and keep the host listener healthy.
No global empty-queue requirement applies. A connection or observation
continuity loss before opening admission invalidates readiness and triggers
existing bounded startup failure or re-verification. Opening admission
uses the same generation and readiness epoch that passed verification.
Normal recovery checks remain authoritative for each Delivery after opening.

### Recover inside the same host lifetime

Persist versioned private phase records at the commit and dispatch boundaries.
Bind each record to registration, host and child instances, target fingerprint
and a transition ID. Require the child to acknowledge the committed exit
request and identify the controlled retirement before leaving. The host
confirms the corresponding clean exit on its own child handle. An unexpected
exit or external signal is not attributable to activation. If the installer
disappears before commit, the pause expires. After commit, a bounded switch attempt continues under the live host.
A repeated install after a lost response queries or joins that transition
rather than submitting a second switch.

After an attributable child exit, only the same still-running host can
dispatch its replacement. Record dispatch intent before spawn and associate
its result with the actual child handle. On an observed, settled startup failure
the listener stays up, status reports the stopped delivery child and one
subsequent install may retry after verifying the target and queue. Ambiguous
startup prohibits a second launch until the previous attempt is known to have
exited. A stale record, a missing PID, a disappeared host, a deliberate stop
or an external manager action grants no startup authority to a later install.
Explicit restart or uninstall supersedes pending recovery. The manager stop
must close admission and retire any child in the service lifetime. Prove on
both platforms that an orphan or reused PID cannot become a competing Worker.
After host loss, require explicit restart with the retained evidence. A live
host never repairs itself by spawning another manager job or rolling back
the selected package.

### Keep the receipt address live for old hook executables

The reported mixed installation has a Homebrew v0.0.2 hook executable and a
newer Worker. It demonstrates ordinary operation with a listener. The
v0.0.2 source retries connection refusal only while a socket entry exists
(`apps/worker/src/delivery.rs:2982` in that tag), and its missing-socket
test returns without waiting (`:3756`). Once connected, the hook has a
bounded durable acknowledgement wait. A candidate-side client spool,
an empty socket pathname, or an inherited descriptor with nobody accepting
does not provide continuity for that executable.

The host continues accepting the legacy JSON report and returning the same
`saved` acknowledgement. Keep the socket address and provider metadata valid
through pause, old child exit, slow startup, and startup failure. Gate on
the existing listener identity, compatible wire format and writable queue
for the saved origin/Node, before prepare, commit and recovery. A legacy or
cached command targeting this supported endpoint qualifies without proving
that it resolves to the candidate. A different address, unsupported format,
or unproven continuity blocks automated activation for that combination.
A settings rewrite alone cannot establish what a running provider invokes.

#### Validate the native session before saving

The host owns an independent provider observation adapter using the saved
Herdr socket and provider resolution. It calls the same bounded native-session
validation currently used by `apps/azami/src/main.rs:1555` and
`apps/worker/src/delivery.rs:667`. Same UID and a well-formed report alone
are insufficient. Save and acknowledge only after a fresh observation
finds exactly one native session matching the report. A successful observation
with zero or multiple matches is a final rejection. An unavailable observation
can be retried within the existing budget, then fails without saving or
sending a durable acknowledgement. These outcomes also apply with no child.
Keep the resulting gap in evidence visible and never infer non-input from it.

If the old session has moved but is still uniquely observable under the
same native identity, the host applies the same identity rule and the server
still checks the original Delivery correlation. A different occupant or a
session that ended before observation cannot justify a receipt. Once saved
from a valid observation, later motion or termination does not invalidate
that historic evidence. A replacement forwards the saved receipt without
rechecking current provider state. The server retains authority over token,
native session and Delivery correlation. A local durable acknowledgement
means validated evidence was stored, not that the server committed it.

#### Claim and settle the durable queue

The host remains sole store owner. Reuse the same-UID intake, private
origin/Node scope, correlation digest and stable Receipt command ID. A child
claims one pending record through the host and submits the unchanged payload.
Bind the host's claim to origin, authenticated Node, child instance, current
server connection generation, command ID, and a unique attempt token. Only
that child on that generation may confirm that claim. The host invalidates
claims on loss of that generation or instance, retains records and gives
the next eligible child a new token. Stale, repeated or mismatched confirms
cannot settle a newer claim. A confirmed outcome is settled on disk before
the host reports settlement to the child.

Use the typed result classification in `apps/worker/src/connection.rs:874`.
A definitive successful or idempotent RPC acknowledgement settles a record
as accepted. An explicit terminal delivery refusal, invalid receipt evidence
or ledger command conflict settles it as rejected with the existing rejected
record and diagnostic; it does not establish server acceptance. Treat
`ledger_event_kind_unavailable` first, ahead of other refusals: retain
with backoff. Transport failure, loss of acknowledgement, unknown outcome,
or a failure outside that terminal classification leaves the identical
record pending, with existing reconnect or retry handling. Do not let an
arbitrary child message stand in for the typed RPC result. Only the active
authenticated child returns the result from this submission. The host maps
the same shared classification before settlement. Receipt retry grants no
authority to retry the input.

Bound bytes, peers and pending records. Queue saturation or storage failure
is explicit and never acknowledged as saved. A known intake fault blocks
planned switching. If it happens after old child exit, preserve prior
accepted records and report the interruption. This contract cannot guarantee
new evidence when the host crashes, the provider cannot be observed or storage
fails.

### Compatibility from v0.0.2

Unattended upgrading directly from v0.0.2 is ineligible. Its Worker does
not support a managed host, safe-point IPC or a proven retirement barrier.
A deliberate service transition to a compatible baseline is needed once
and may have a receipt socket gap. For transitions that explicitly support
a retained v0.0.2 hook, test its actual executable against the preserved
listener. Support for that hook is conditional on the documented transition.
Package downloads and automatic orchestration are future work.

### Report the transition through existing commands

Use typed failures and existing output conventions. Report no-op, busy,
unsupported host or receipt path, target changed, replacement failed or
ambiguous, and verified activation. Distinguish managed host PID from the
delivery child PID and report retained receipt evidence separately from
server-confirmed delivery. Offer retry with `worker install` only when
the live host can reconcile safely. Offer explicit restart for a deliberate
stop or an unsupported bootstrap, with its receipt limitation clear.

## Acceptance suites and release gate

### Steady-state deployment acceptance

Under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md),
v0.0.3 acceptance uses matching build artifacts and a fresh public Ledger.
Record exact versions and digests. Exercise supported macOS and Linux targets
with Claude Code and Codex fixtures. Run actual delivered text unchanged and
verify one input, Task and Member association, receipts, and the report
reaching the coordinator. Use `team` and `task write` in candidate guidance.
Verify that unsupported pairings fail clearly and are ineligible for
automatic updates.

Keep the eight server/Worker/CLI combinations as a gate for a future
release that explicitly promises full previous-stable (P) and candidate
(N) interoperability. For each supported transition, run the actual hook
executables with a listening Worker. Include a retained P command and a
stable entry resolving to N wherever those paths are supported. Record the
stored command and effective executable. Use disposable homes, databases,
provider endpoints, and service managers. Local hook and host/child
continuity tests remain distinct from mixed public deployment acceptance.

### Stage 2 activation acceptance

Hold replacement startup at a deterministic barrier after the old delivery
child exits. Keep the live listener at the same address and assert its host
identity and queue ownership. Fire the hooks required by the supported
transition, including cached provider commands, stable commands resolving
to N, and N hooks. Include the actual v0.0.2 executable only in a transition
that explicitly supports retaining that hook. Require a durable
acknowledgement for a uniquely observed native session while no child is
running. Send a different session, a duplicate native ID
and an unavailable observation and assert no acknowledgement or queued
record. Move or end a validated session before reattachment and verify its
saved evidence still forwards. Separately commit a receipt at the server,
drop the reply, replace the child and retry the same command ID and payload.
Inject stale confirms from the old claim. Count one ledger Receipt and one
provider input independently. Exercise backlog, lost ack,
late hook after startup failure, full queue and persistence failures. Test
an actually absent listener separately and require pre-stop refusal for a
legacy backend that cannot provide listener continuity. The provider hook's
shell exit alone does not prove durable acceptance.

Test fenced and unfenced offers, Event kind disabled with capability present,
a reservation in transit at the barrier, and Task/seat changes after it.
Prove refusal keeps the old Worker live and a qualifying offer returns only
under the new eligible generation. Use phase barriers for pre-commit timeout,
server disconnect on either side of commit, offer races, installer death after
commit, child exit, ambiguous dispatch and startup failure. Exercise intentional
manager stop, stale records, loss of host and external service action. Assert
the number of admitted inputs and child launches, preserved service and
settings bytes, hook protocol compatibility, and readiness on both backends.
Host/child compatibility must hold across the supported later target range
before claiming unattended activation.

The matrix must not rewrite emitted commands or install compatibility aliases inside its harness. Any aliases or version-aware rendering needed to pass are product compatibility work in their owning change. Missing baseline assets, unsupported safe activation, skipped required providers/platforms, or failed commands block automatic-update eligibility. Record exact artifacts, commands, results, and explicit skips in release evidence. This gate does not prevent publishing this preparatory install feature with honest limitations; it prevents enabling automatic updates from an incompatible baseline.

## Risks / Trade-offs

- Older baselines lack safe activation → require a documented deliberate transition once; never mark that pair eligible automatically.
- Durable late-receipt handling is broader than a service restart → implement and test it before claiming safe activation; retain existing delivery evidence boundaries.
- Continuous work may exhaust the bounded drain → report busy and keep working; avoid an indefinite install command or hidden scheduled restart.
- Content identity races with package replacement → retain startup evidence, recheck the target, and fail visibly on uncertainty.
- Run the Stage 1 naming fixtures against actual release artifacts. Use unchanged delivered text for every supported combination.

## Migration Plan

1. Ship stage 1 with saved-plan and stopped-state behavior, owned hook convergence, and existing explicit skill installation. Preserve the service-autostart registration and restart contracts.
2. Build and verify stage 2 as a separate release step. Preserve existing manifests and startup readers. Validate the admission, recovery, and receipt changes together before enabling qualified activation through install.
3. Record steady-state and activation acceptance separately. Unsupported older baselines require a documented deliberate transition.
4. A future automatic-update change may enable only proven compatible stable transitions. RC/develop builds and Homebrew acquisition retain their existing channels.
5. Rolling back the CLI is not permission to roll back stored state or kill a Worker. An older reader that cannot understand new private transition state must fail safely; document cleanup/recovery with the compatible version. Package rollback remains explicit and subject to existing storage compatibility policy.

No runtime acceptance, performance trial, or live installation was executed for this design. All implementation tests below are planned work.
