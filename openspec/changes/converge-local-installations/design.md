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

Stage 2 will establish independent ownership evidence that binds the saved socket and Codex home to the generated command. This would let a later install reuse omitted routing values across shell environments while preserving ambiguous or edited entries.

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
| Starting | The host dispatches one child for the transition. Its gate stays closed until identity, authenticated Node, receipt-store access, subscription and observation readiness have been verified. |
| Complete | The host opens the new gate and reports verified activation. The receipt listener has remained available throughout. |

At the admission boundary count queued offers, provider submission and input
authorization, readiness or uncertain-input recovery checks, capacity
responses, and the corresponding report or Receipt writes. An offer read but
not admitted creates no input or synthetic deferral. Stop taking new offers
where possible while keeping the lease, and rely on existing reservation and
reoffer semantics when the old stream closes. The implementation must prove
that undrained subscriptions cannot deadlock heartbeats or reports, and that
unaccepted offers are recoverable. A pending provider input or unresolved
network outcome prevents preparation from succeeding. A prompt may have
already reached the agent even though its hook has not fired. Durable
correlation and intake preserve that later evidence without waiting for the
agent to respond. Never infer non-input or try another delivery route from
a missing Receipt, timeout or disconnect.

Use the existing 30-second shutdown scale as a preparation budget. Before
commit, expiry or cancellation releases the pause and returns busy with
`worker install` as the retry. A lost connection or changed observation
generation invalidates preparation. Commit and expiry are serialized in
the host, with the child gate still closed and its prepared generation
verified. Commit authority expires before any unmatched request can stop
a process. Installation never force-kills the old child.

### Recover inside the same host lifetime

Persist versioned private phase records at the commit and dispatch boundaries.
Bind each record to registration, host and child instances, target fingerprint
and a transition ID. Require the child to acknowledge the committed exit
request and identify the controlled retirement before leaving. The host
confirms the corresponding clean exit on its own child handle. An unexpected
exit or external signal is not attributable to activation. An installer disappearing before commit leaves a pause that
expires. After commit, a bounded switch attempt continues under the live host.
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

Reuse the existing same-UID intake, private origin/Node-scoped receipt store,
correlation digest and stable command ID. Only the host owns and publishes
queue records. Accept a bounded report, validate its shape and peer, and
acknowledge only after durable acceptance, using the existing persistence
contract. Give a child a bounded read/submit/confirm interface matching the
store's attribution and idempotency. Retain a record until a definitive
server acknowledgement or existing terminal disposition. Lost acknowledgement
allows receipt retry by stable ID and grants no authority to replay input.
Preserve pre-existing records on bootstrap. A child cannot retag records
for a different server or Node. The host must remain responsive without
waiting for the child, server connection or diagnostic output.

Bound bytes, active peers and pending records. Queue saturation or storage
failure is explicit and never acknowledged as saved. A known capacity or
storage problem blocks planned switching and is visible in existing status
and diagnostics. If it happens after the old child exits, preserve accepted
records and report the interruption. A host crash or failing storage can
still interrupt intake. Document that limit and verify the queue survives
an explicit restart.

### Save verified hook routing when hooks are installed

Keep this task separate from Worker activation eligibility. Record independent
owner-only evidence of each newly generated hook's exact command and placement
plus its socket and Codex home, scoped to the settings file. Publish under
the settings writer's lock with versioned records and recoverable old/new
digests. A record authorizes reuse only when it matches the actual managed
entry, including its routing and placement. A crash between writes or
ambiguous evidence fails closed without overwriting either provider's
settings. On existing installs without a record, establish it only when
the exact generated entry can be independently verified under Stage 1's
rules. Preserve edited entries and leave unrelated hooks and skills alone.
The receipt listener's compatibility never depends on running hooks install.

### Report the transition through existing commands

Use typed failures and existing output conventions. Report no-op, busy,
unsupported host or receipt path, target changed, replacement failed or
ambiguous, and verified activation. Distinguish managed host PID from the
delivery child PID and report retained receipt evidence separately from
server-confirmed delivery. Offer retry with `worker install` only when
the live host can reconcile safely. Offer explicit restart for a deliberate
stop or an unsupported bootstrap, with its receipt limitation clear.

## Acceptance suites and release gate

### Steady-state mixed-version acceptance

Use exact previous stable (P) and candidate (N) artifacts with recorded versions and digests. Exercise the eight server/Worker/CLI combinations on supported macOS and Linux targets with Claude Code and Codex fixtures. Run actual delivered text unchanged and verify one input, task and member association, receipts, and the report reaching the coordinator. Use `team` and `task write` in candidate guidance and retain the previous release's emitted text.

With the Worker already listening, run the actual P and N hook executables against both Worker versions. Include a retained P command that still invokes P and the same stable entry resolving to N after package replacement. Record both the stored command and effective executable. Use disposable homes, databases, provider endpoints and service managers.

### Stage 2 activation acceptance

Hold replacement startup at a deterministic barrier after the old delivery
child exits. Keep the live listener at the same address and assert its host
identity and queue ownership. Fire actual retained v0.0.2 hook executables
from a versioned address, cached provider commands, stable commands resolving
to N, and N hooks. Require the legacy durable acknowledgement while no child
is running, then release the barrier and verify the receipt reaches the
correct delivery once, with no input replay. Exercise backlog, lost ack,
late hook after startup failure, full queue and persistence failures. Test
an actually absent listener separately and require pre-stop refusal for a
legacy backend that cannot provide listener continuity. The provider hook's
shell exit alone does not prove durable acceptance.

Use phase barriers for pre-commit timeout, offer races, installer death after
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
- Run the Stage 1 naming fixtures against actual release artifacts. Use the acceptance gate to expose incompatible old emitted commands.

## Migration Plan

1. Ship stage 1 with saved-plan and stopped-state behavior, owned hook convergence, and existing explicit skill installation. Preserve the service-autostart registration and restart contracts.
2. Build and verify stage 2 as a separate release step. Preserve existing manifests and startup readers. Validate the admission, recovery, and receipt changes together before enabling qualified activation through install.
3. Record steady-state and activation acceptance separately. Unsupported older baselines require a documented deliberate transition.
4. A future automatic-update change may enable only proven compatible stable transitions. RC/develop builds and Homebrew acquisition retain their existing channels.
5. Rolling back the CLI is not permission to roll back stored state or kill a Worker. An older reader that cannot understand new private transition state must fail safely; document cleanup/recovery with the compatible version. Package rollback remains explicit and subject to existing storage compatibility policy.

No runtime acceptance, performance trial, or live installation was executed for this design. All implementation tests below are planned work.
