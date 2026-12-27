# Tasks

The two stages have separate release criteria. Tasks are tracked separately for each stage.

## 1. Stage 1: Installation convergence

The [service tests](../../../apps/azami/src/worker_service/path_tests.rs), [hook tests](../../../apps/cli/src/hook_settings.rs), and [skill tests](../../../apps/cli/src/skills/tests.rs) cover repeat installation. The isolated macOS HTTPS/SQLite rehearsal also kept the Node, both hook configurations, and all four skill entry points across a development-build update and removed the local integration. It used a service fixture.

## 2. Stage 2: Activation and recovery

- [ ] 2.1 Qualify the managed host/child boundary under the existing registration and receipt socket. Verify fresh installation, deliberate bootstrap, host and child identity, and refusal of unsupported host or target versions on macOS and Linux.
- [ ] 2.2 Qualify bounded, durable host receipt intake and fresh native-session verification. Exercise correct, wrong, ambiguous, ended and unobservable sessions with no child, and forwarding after movement or termination. Bind queue confirmation to origin, Node, child, generation, command ID and attempt. Verify stale confirms, typed terminal rejection, retry, and lost response after a server commit.
- [ ] 2.3 Qualify authenticated transition control, the atomic admission pause, and the generation-scoped reservation barrier. Verify the Event-gate fallback, in-transit and unfenced offers, reoffer eligibility and changes to Task or seat, active input, and disconnect on either side of commit.
- [ ] 2.4 Reconcile only a proven transition-owned child exit. Verify installer loss, lost commit response, deliberate or external stop, stale records, host loss, ambiguous dispatch, target change, startup failure, orphans and concurrent installers. Verify readiness before reopening admission. Render typed outcomes through install/status.

## 3. Separate acceptance suites

- [ ] 3.1 Run steady-state acceptance with matching exact server/Worker/CLI artifacts on supported platforms and both providers under ADR 0012. Execute delivered commands unchanged, run the actual hooks used by each supported transition, and verify reports, Task state, and Delivery outcomes. Test clean refusal for unsupported peers.


## Consolidated acceptance

- [ ] Qualify current install, repair and replacement around endpoints and hooks, including preserving unowned service definitions, refusal of unsupported marker formats, saved Receipt continuity and rejected incompatible child replacement, and actionable configuration and rollback guidance.
- [ ] Qualify route and ownership conflict recovery on installed builds. Verify refusal before changing either provider file when the conflict is known during preflight. An edit or lock conflict during application preserves the affected file and reports any provider already updated.

## After v0.0.3: Automatic update eligibility

These checks are separate from the [v0.0.3 in-work replacement gate](../../../docs/roadmap/v0-0-3.md#completion-criteria).

- [ ] 3.2 Test activation with a deterministic interval without a delivery child while the receipt listener remains live. Run candidate hooks and stable paths changed by package replacement for the supported transition. Run the retained executable only for an explicitly supported transition. Assert validated durable acknowledgement before startup, eventual receipt delivery, one ledger Receipt and one provider input as separate counts after a lost response, and refusal before stopping when continuity is unproven. Compare absent-socket behavior separately.
- [ ] 3.3 Verify the stage 2 release evidence covers admission pause, interrupted recovery, intentional stops, and receipt continuity together. Run strict OpenSpec and workspace checks after implementation. Record each failed or unavailable test.
- [ ] 3.4 Require both acceptance suites for automatic-update eligibility. Verify a failed command, blocked hook transition, or missing required coverage makes the affected pair ineligible. Require all eight combinations when a future release promises full previous-stable/candidate interoperability.
