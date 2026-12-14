# Tasks

The two stages have separate release criteria. Tasks are tracked separately for each stage.

## 1. Stage 1: Installation convergence

- [x] 1.1 Derive repeated installation from the locked owned manifest. Test saved Herdr socket, PATH, configuration and working directory, explicit conflicts, and preservation of the registration bytes.
- [x] 1.2 Verify same-build repeated install leaves the running process unchanged and intentionally stopped installation stays stopped with explicit restart guidance, including when Herdr is unavailable. Check against the repeat-registration scenarios in `autostart-services`.
- [x] 1.3 Converge verifiably owned hooks through a stable executable entry where available. Test Homebrew symlink replacement, direct relocation, edited hooks, matching provider arguments, and refusal on routing mismatches.
- [x] 1.4 Verify explicit `skills install` retains its revision, ownership and edit rules, and repeating Worker or hook installation leaves skills untouched. Document the separate install operations and Homebrew ownership.
- [x] 1.5 Verify and document the stage 1 release scope, including unchanged service process state on repeat install. Run strict OpenSpec validation and the workspace check.

## 2. Stage 2: Activation and recovery

- [ ] 2.1 Add executable and process identity, authenticated local control, and atomic admission pause. Test same-version rebuilds, unsupported Workers, active input, queued offers, timeout, and commit versus expiry without force-stop or replay.
- [ ] 2.2 Add the durable receipt handoff and verify effective-hook eligibility before prepare, commit and recovery. Test paused input with ongoing receipts, invalid evidence, duplicate replay, and delayed startup.
- [ ] 2.3 Reconcile only a proven transition-owned stop. Test interruption after committed exit and before startup, deliberate stop with and without stale evidence, superseding operator actions, ambiguous dispatch, startup failure, and concurrent installers on macOS and Linux.
- [ ] 2.4 Verify typed busy, unknown, compatibility blocked, stopped and startup failure results. Document explicit restart, hook and provider session reconciliation, and the boundaries of interrupted recovery.
- [ ] 2.5 Establish independent ownership evidence for the generated Codex hook and its saved socket and home. With verified evidence, reuse omitted routing values when the install environment changes. Test a valid saved route, a tampered route, and missing ownership evidence. Preserve both provider files on conflict.

## 3. Separate acceptance suites

- [ ] 3.1 Run steady-state acceptance with exact previous stable and candidate artifacts for all eight server/Worker/CLI combinations, supported platforms and both providers. Execute actual delivered commands, old and new hooks with a listening Worker, and reports, then verify task and delivery state.
- [ ] 3.2 Run independent activation acceptance with an enforced socket gap. Exercise retained previous hook executables, previous hook commands resolving to the candidate via a stable entry, and candidate hook executables. Verify durable evidence for supported combinations and refusal before stopping for a retained v0.0.2 hook that cannot survive the gap.
- [ ] 3.3 Verify the stage 2 release evidence covers admission pause, interrupted recovery, intentional stops, and receipt continuity together. Run strict OpenSpec and workspace checks after implementation. Record each failed or unavailable test.
- [ ] 3.4 Require both acceptance suites for automatic-update eligibility. Verify a failed command, blocked hook transition, or missing required coverage makes the affected pair ineligible.
