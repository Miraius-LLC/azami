# Tasks

The two stages have separate release criteria. Tasks are tracked separately for each stage.

## 1. Stage 1: Installation convergence

- [x] 1.1 Derive repeated installation from the locked owned manifest. Test saved Herdr socket, PATH, configuration and working directory, explicit conflicts, and preservation of the registration bytes.
- [x] 1.2 Verify same-build repeated install leaves the running process unchanged and intentionally stopped installation stays stopped with explicit restart guidance, including when Herdr is unavailable. Check against the repeat-registration scenarios in `autostart-services`.
- [x] 1.3 Converge verifiably owned hooks through a stable executable entry where available. Test Homebrew symlink replacement, direct relocation, edited hooks, matching provider arguments, and refusal on routing mismatches.
- [x] 1.4 Verify explicit `skills install` retains its revision, ownership and edit rules, and repeating Worker or hook installation leaves skills untouched. Document the separate install operations and Homebrew ownership.
- [x] 1.5 Verify and document the stage 1 release scope, including unchanged service process state on repeat install. Run strict OpenSpec validation and the workspace check.

## 2. Stage 2: Activation and recovery

- [ ] 2.1 Introduce the managed host/child boundary under the existing registration. Retain the legacy socket, metadata and receipt protocol. Verify fresh installation, deliberate bootstrap, host and child identity, and refusal of unsupported host or target versions on macOS and Linux.
- [ ] 2.2 Implement bounded, durable receipt intake in the host using the existing private store. Keep fresh native-session verification in the host. Exercise correct, wrong, ambiguous, ended and unobservable sessions with no child, and forwarding after movement or termination. Bind queue confirmation to origin, Node, child, generation, command ID and attempt. Verify stale confirms, typed terminal rejection, retry, and lost response after a server commit.
- [ ] 2.3 Add authenticated private transition control and atomic admission pause. Negotiate the generation-scoped reservation barrier. Verify the Event-gate fallback, in-transit and unfenced offers, reoffer eligibility and changes to Task or seat, active input, and disconnect on either side of commit.
- [ ] 2.4 Reconcile only a proven transition-owned child exit. Verify installer loss, lost commit response, deliberate or external stop, stale records, host loss, ambiguous dispatch, target change, startup failure, orphans and concurrent installers. Verify readiness before reopening admission. Render typed outcomes through install/status.

## 3. Separate acceptance suites

- [ ] 3.1 Run steady-state acceptance with exact previous stable and candidate artifacts for all eight server/Worker/CLI combinations, supported platforms and both providers. Execute actual delivered commands, old and new hooks with a listening Worker, and reports, then verify task and delivery state.
- [ ] 3.2 Test activation with a deterministic interval without a delivery child while the receipt listener remains live. Run retained v0.0.2 and candidate executables and stable paths changed by package replacement. Assert validated durable acknowledgement before startup, eventual receipt delivery, one ledger Receipt and one provider input as separate counts after a lost response, and refusal before stopping when continuity is unproven. Compare absent-socket behavior separately.
- [ ] 3.3 Verify the stage 2 release evidence covers admission pause, interrupted recovery, intentional stops, and receipt continuity together. Run strict OpenSpec and workspace checks after implementation. Record each failed or unavailable test.
- [ ] 3.4 Require both acceptance suites for automatic-update eligibility. Verify a failed command, blocked hook transition, or missing required coverage makes the affected pair ineligible.

### Implementation progress

The reservation audit and negotiated retirement control are implemented as
prerequisites. The audit checks the committed reservation under the ledger
writer fence. The retirement RPC is additive and leaves the v0.0.2 heartbeat
contract intact. Receipt storage and settlement can be owned independently
of the delivery connection. The isolated receipt-host integration exercises a
real receipt RPC and Ledger with a counting provider fixture, including lost
response, unchanged command replay and a stale claim.

The managed service still uses its existing single-process entry point.
Process supervision, host-to-child control, startup readiness and installer
reconciliation must be integrated before these tasks or the activation
acceptance gate can close. In particular the server-side reservation controls
do not by themselves prove that a child has drained its local input work.

The prerequisite patch passed the isolated `mise run check` (exit 0, 837
passed, 38 skipped) and OpenSpec strict validation (50 passed). Earlier checks
caught an existing heartbeat declaration change and a test lint. The patch
now uses a separate RPC and preserves the old declaration. PostgreSQL and
the managed-process and exact-artifact activation suites were not run.
