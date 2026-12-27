# Agent-assisted seat reconnection

Use one explicit `azami member reconnect` from a replacement Claude
conversation in the same live Herdr pane. The enrolled Worker must have
observed the previous Claude in that pane under the same OS user and
must positively verify that its process generation has ended. This
applies to the coordinator and other Members. The existing Claude
continuation path still handles verified `/clear` and transcript lineage.
[Proposed contract](../../openspec/changes/archive/2026-12-21-reconnect-member-seat/specs/coordinator-seat-recovery/spec.md).

## Current behavior

A placement records a Node, an opaque target, and a native session identity.
A seated command also needs current proof for that placement. If the
conversation disappears, its Member ID, Role, Tasks, and Messages remain in
the Ledger. The stale binding can make those records inaccessible from the
new conversation. The other Members keep their placements. A separate Team
would neither bring across the old work nor free its occupied seats.
[Placement model](../../domain/formation/src/run/seating.rs#L25),
[Member proof validation](../../apps/server/src/worker_access.rs#L127),
[restoration fixture](../reviews/seat-restoration-fixture.md).

| Event | What happens to the seat today | Evidence |
| --- | --- | --- |
| Claude Code `/clear` | A new native session starts in the same process. The managed `SessionEnd` and `SessionStart` hooks with the `clear` matcher supply the before and after evidence. The Worker claims the seat on the next qualifying foreground prompt after verifying that evidence. A delayed, detached, or Delivery-marked prompt can leave the old placement in place. | [Managed hook settings](../../apps/cli/src/hook_settings.rs#L354), [Worker continuation intake](../../apps/worker/src/continuation.rs#L87), [clear matching](../../plugins/herdr/src/observation.rs#L99), [two-Ledger acceptance](../../openspec/changes/archive/2026-12-21-claim-continuation-seat/verification.md#L163). |
| Exit and start again in the same pane | A fresh Claude Code or Codex launch can have a different native session even when the pane stays the same. A plain launch gives the Worker no verified lineage to the old placement. A Claude resume can continue the seat if the provider verifies the exact transcript relationship and the previous process has exited. | [Exit and fresh-launch trials](agent-exit-clear.md), [native identity observations](../reviews/seat-continuity-after-clear.md), [Claude resume acceptance](../../openspec/changes/archive/2026-12-21-claim-continuation-seat/verification.md#L163). |
| Unexpected process exit | The placement stays recorded. Recovery needs fresh evidence of the replacement and of the old binding's retirement, or provider evidence for the existing continuation path. The signal trials observed non-clear lifecycle events. A hard crash can leave no lifecycle event to correlate. Work already admitted for native input can have an uncertain outcome. | [Signal trials](agent-exit-clear.md#L129), [Server rebind observation check](../../apps/server/src/workers/registry.rs#L1016), [recovery and Message rules](../../openspec/changes/archive/2026-12-27-recover-coordinator-seat/specs/coordinator-seat-recovery/spec.md). |
| Machine restart | A returning Worker must establish a fresh observation. If it still verifies the original placement and caller, ordinary seated access can return. If the target or session changes, a fresh observation alone grants no access. The restoration fixture exercised matching and changed bindings after a Worker restart with simulated Herdr. It provides no result for a real machine reboot. | [Restoration fixture](../reviews/seat-restoration-fixture.md), [Member proof validation](../../apps/server/src/worker_access.rs#L127). |

The reported incident on December 20 followed a fresh Claude launch in the
same pane after a handoff. The new conversation acquired no seat until the
owning Operator used `operator save` and `member rebind lead --operator`.
Peers still occupied their old placements. Only the Azami `UserPromptSubmit`
hook was reported in the installed settings. This report illustrates the
fresh-launch case. The installed hook set and runtime were not independently
checked for this research.

Installing the managed Claude session hooks alongside `UserPromptSubmit`
addresses `/clear` when the Worker can match the lifecycle pair and the next
eligible prompt arrives within the applicable evidence window. A clear event
itself only records evidence. The same rule applies to coordinators. The
continuation specification includes coordinator placements, and the shared
writer preserves the Role when the verified enrolled Worker carries the
placement forward. The hooks cannot prove continuity from an unrelated
fresh launch. The current recovery intent for a stale coordinator without
lineage requires the owning Operator and a verified replacement on the same
Node and target. [First-run setup and hooks](../architecture/agent-and-shell-integration.md),
[continuation scope](../../openspec/changes/archive/2026-12-21-claim-continuation-seat/specs/continuation-seat-claim/spec.md),
[continuation writer](../../packages/storage/src/ledger/continuation.rs#L452),
[current coordinator recovery](../../openspec/changes/archive/2026-12-27-recover-coordinator-seat/specs/coordinator-seat-recovery/spec.md).

## Isolated Claude restart follow-up

The macOS fixture used Herdr 0.9.5, stock Claude Code 2.1.348, a
disposable named Herdr session and configuration, a private home, and a
loopback model stub. Outbound IP access outside loopback was blocked.
No Azami Worker or Server ran in the fixture. A disposable pane shell
started Claude twice from a fixture FIFO. Both invocations used plain
`claude` with no session ID, resume flag, or agent launcher. The fixture
observed the old foreground, sent SIGTERM only to that process, and
waited until the shell returned and the old PID was absent before
starting the replacement. The same Herdr API peer, pane and pane shell
remained in use.

- At each launch, `SessionStart` reported a distinct generated
  conversation ID matching the per-PID Claude registration, with zero
  model requests and no transcript yet. The registered native socket
  peer matched the foreground Claude's PID and UID. This establishes
  availability by startup, before any turn, for this fixture. It does
  not establish whether registration precedes the hook or how soon
  a product Worker publishes its revision.
- The fixture sent one synthetic prompt through the replacement's
  verified private native socket. The loopback model requested a Bash
  tool call. The CLI probe connected to a scratch Unix listener. Its
  kernel peer UID matched Claude's, its PID ancestry included the new
  foreground Claude, and `CLAUDE_CODE_SESSION_ID` matched the
  registration. A separate initial-prompt launch showed the same
  caller relationship. No keys or text were entered into the pane.
- The probe also invoked the installed `azami member show`, which exited
  without a configured Worker. The socket peer measured here was the
  CLI probe. This confirms availability of the existing identity
  signals for a tool-launched CLI. The production Rust proof path,
  Worker publication timing, Linux, abrupt termination and a real seat
  transfer remain unverified by this fixture. The trial needed no
  build.

## Why this scope

The initial alternatives were a prior handoff to a reserved successor,
recovery with a standing grant and verified endpoint ownership, or both.
A prior handoff cannot recover a crash without a grant already in place.
A verified launcher and a new grant cannot explain who should inherit a
seat in the reported bare restart without adding that launch path to the
normal workflow.

The selected rule treats the same still-running pane under the same OS
user as eligible for recovery after the old process ends. It adds no
per-seat delegation, launcher, token or migration. Another conversation
doing unrelated work in that same pane can also inherit the seat,
including its private work and any coordinator authority. Use a
different pane for unrelated work. Herdr restart or live update, machine
restart, Codex, and loss of the previous Worker observation are outside
this rule. A same-looking pane ID after a restore is insufficient.

The reconnect intent uses the shared rebind transaction to preserve the
same Member, Role, Tasks, Reports, and retained Messages. Retire old
proofs and input admission, advance only eligible pending notices, and
keep any earlier or uncertain input attached to its original Delivery.
Use an immutable Team ID if the same verified caller has more than one
candidate. Reconcile an uncertain reply by the original Command ID.
Use the existing authorized manual recovery when required evidence is
unavailable. [Reconnect design](../../openspec/changes/archive/2026-12-21-reconnect-member-seat/design.md).
