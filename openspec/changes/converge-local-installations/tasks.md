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

- [ ] 3.1 Exercise matching Server, Worker, and CLI artifacts in supported login contexts. On macOS and Linux, run the supported provider hooks and verify the delivered commands, Reports, Task state, and Delivery outcomes. On Windows, use the installed Herdr manual workflow and verify the Result and closure with zero automatic input permissions and start Receipts. Check unsupported peers at the managed host boundary.

## Consolidated acceptance

- [ ] Qualify current install, repair and replacement around endpoints and hooks, including preserving unowned service definitions, refusal of unsupported marker formats, saved Receipt continuity and rejected incompatible child replacement, and actionable configuration and rollback guidance.
- [x] Qualify route and ownership conflict recovery on installed builds. Verify refusal before changing either provider file when the conflict is known during preflight. An edit or lock conflict during application preserves the affected file and reports any provider already updated.

## After v0.0.3: Automatic update eligibility

These checks are separate from the [v0.0.3 in-work replacement gate](../../../docs/roadmap/v0-0-3.md#completion-criteria).
