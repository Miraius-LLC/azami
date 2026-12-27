# Tasks

The two stages have separate release criteria. Tasks are tracked separately for each stage.

## 1. Stage 1: Installation convergence

- [x] 1.1 Derive repeated installation from the locked owned manifest. Test saved Herdr socket, PATH, configuration and working directory, explicit conflicts, and preservation of the registration bytes.
- [x] 1.2 Verify same-build repeated install leaves the running process unchanged and intentionally stopped installation stays stopped with explicit restart guidance, including when Herdr is unavailable. Check against the repeat-registration scenarios in `autostart-services`.
- [x] 1.3 Converge verifiably owned hooks through a stable executable entry where available. Test Homebrew symlink replacement, direct relocation, edited hooks, matching provider arguments, and refusal on routing mismatches.
- [x] 1.4 Verify explicit `skills install` retains its revision, ownership and edit rules, and repeating Worker or hook installation leaves skills untouched. Document the separate install operations and Homebrew ownership.
- [x] 1.5 Verify and document the stage 1 release scope, including unchanged service process state on repeat install. Run strict OpenSpec validation and the workspace check.

The [service tests](../../../apps/azami/src/worker_service/path_tests.rs), [hook tests](../../../apps/cli/src/hook_settings.rs), and [skill tests](../../../apps/cli/src/skills/tests.rs) cover repeat installation. The isolated macOS HTTPS/SQLite rehearsal also kept the Node, both hook configurations, and all four skill entry points across a development-build update and removed the local integration. It used a service fixture.

## 2. Stage 2: Activation and recovery

- [ ] 2.1 Introduce the managed host/child boundary under the existing registration. Retain the legacy socket, metadata and receipt protocol. Verify fresh installation, deliberate bootstrap, host and child identity, and refusal of unsupported host or target versions on macOS and Linux.
- [ ] 2.2 Implement bounded, durable receipt intake in the host using the existing private store. Keep fresh native-session verification in the host. Exercise correct, wrong, ambiguous, ended and unobservable sessions with no child, and forwarding after movement or termination. Bind queue confirmation to origin, Node, child, generation, command ID and attempt. Verify stale confirms, typed terminal rejection, retry, and lost response after a server commit.
- [ ] 2.3 Add authenticated private transition control and atomic admission pause. Negotiate the generation-scoped reservation barrier. Verify the Event-gate fallback, in-transit and unfenced offers, reoffer eligibility and changes to Task or seat, active input, and disconnect on either side of commit.
- [ ] 2.4 Reconcile only a proven transition-owned child exit. Verify installer loss, lost commit response, deliberate or external stop, stale records, host loss, ambiguous dispatch, target change, startup failure, orphans and concurrent installers. Verify readiness before reopening admission. Render typed outcomes through install/status.

## 3. Separate acceptance suites

- [ ] 3.1 Run steady-state acceptance with matching exact server/Worker/CLI artifacts on supported platforms and both providers under ADR 0012. Execute delivered commands unchanged, run the actual hooks used by each supported transition, and verify reports, Task state, and Delivery outcomes. Test clean refusal for unsupported peers.

### Implementation progress

Managed startup separates the local receipt listener from the delivery
process. Repeat installation uses the saved registration and asks the live
host to switch a compatible child. The host keeps a verified copy of the
selected executable for that child. The old child pauses new offers after
local delivery work drains, and the server checks reserved deliveries under
the ledger writer fence. The additive retirement RPC preserves the v0.0.2
heartbeat declaration. The next child checks its generation, fenced offer
support, and the initial provider snapshot before opening admission.

The isolated receipt-host integration covers a committed receipt response
lost during replacement, stale confirmation, and retry with the original
command ID. It measures provider inputs and ledger Receipts separately.
The process fixture covers a real delivery child, installer disconnect, and
the same receipt socket across the handoff without a live service manager.
The control regressions exercise installer loss before commit, a reconnecting
old child while commit is unresolved and a receipt is pending, and a stop
whose delivery child outlives the wait budget. Retained receipt tests verify
increasing retry delays while other receipts proceed.

The acceptance items remain open for exact published artifact combinations,
real service managers on both platforms, and unattended update eligibility.
An old single-process Worker requires an explicit restart to introduce the
managed host. A live upgrade only retries a verified transition-owned exit
within the same host. A lost host or an ambiguous exit requires inspection.

## Consolidated acceptance

- [ ] Qualify current install, repair and replacement around endpoints and hooks, including preserving unowned service definitions, refusal of unsupported marker formats, saved Receipt continuity and rejected incompatible child replacement, and actionable configuration and rollback guidance.
- [x] Verify repeat hook installation and preservation of independently edited settings in isolation. See the [hook installer tests](../../../apps/cli/src/hook_settings.rs) and the macOS rehearsal above.
- [ ] Qualify route and ownership conflict recovery on installed builds. Verify refusal before changing either provider file when the conflict is known during preflight. An edit or lock conflict during application preserves the affected file and reports any provider already updated.

## After v0.0.3: Automatic update eligibility

These checks are separate from the [v0.0.3 in-work replacement gate](../../../docs/roadmap/v0-0-3.md#completion-criteria).

- [ ] 3.2 Test activation with a deterministic interval without a delivery child while the receipt listener remains live. Run candidate hooks and stable paths changed by package replacement for the supported transition. Run the actual retained v0.0.2 executable only when the transition explicitly supports it. Assert validated durable acknowledgement before startup, eventual receipt delivery, one ledger Receipt and one provider input as separate counts after a lost response, and refusal before stopping when continuity is unproven. Compare absent-socket behavior separately.
- [ ] 3.3 Verify the stage 2 release evidence covers admission pause, interrupted recovery, intentional stops, and receipt continuity together. Run strict OpenSpec and workspace checks after implementation. Record each failed or unavailable test.
- [ ] 3.4 Require both acceptance suites for automatic-update eligibility. Verify a failed command, blocked hook transition, or missing required coverage makes the affected pair ineligible. Require all eight combinations when a future release promises full previous-stable/candidate interoperability.
