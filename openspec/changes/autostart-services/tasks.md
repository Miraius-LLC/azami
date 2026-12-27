# Tasks

## 1. macOS Worker

- [x] 1.1 Add macOS-only Worker install/status/restart/uninstall and typed localized failures. Verify clap and JSON behavior while unsupported service actions remain absent.
- [x] 1.2 Implement the minimal owned LaunchAgent adapter, private manifest/lock/log files, absolute invocation entry and config/runtime paths, safe plist rendering, and partial-state recovery. Verify repeated installs, foreign/edited files, failed manager calls, and atomic writes using disposable paths and a fake manager.
- [x] 1.3 Resolve and verify Herdr using existing precedence before registration; persist the selection without secrets or environment snapshots. Verify late Herdr startup and same-path recovery, unavailable/non-Herdr endpoint rejection, and unchanged repeat install without a live provider. Detect an existing manual Worker without stopping it.
- [x] 1.4 Implement graceful restart/uninstall and status with separate manager/process/provider/server/build evidence. Verify no force kill or replacement after stop timeout, selected-entry binary updates, retained enrollment/receipts/logs and running-versus-selected identity.
- [x] 1.5 Document install/repeat/status/binary-swap/restart/uninstall screens, log viewing and retention, and the project owner's manual login/reboot acceptance procedure. Verify examples against the executable and record actual disposable acceptance results and skips; never reboot this machine or touch its daily Worker.

- [x] 1.6 Protect plist creation/removal against concurrent writers; verify creation during Herdr wait, edits during stop, and edits through open descriptors after retirement without deleting retained files.
- [x] 1.7 Bound live macOS Worker logs and decouple disk writes; retain separate startup identity and verify saturation, retention and actual Worker status after log retirement.
- [x] 1.8 Document returning to foreground operation and record the post-d383211 full check, isolated OS cleanup and unexecuted user reboot checks.

- [x] 1.9 Retain retired definitions with reported paths, preserve early startup errors and bounded final-line drains, document socket-preserving transitions, and test over ten minutes of provider retry with an advanced clock.

- [x] 1.10 Preserve installer absolute PATH on both platforms, retain it on repeat install, expose native Codex diagnostics, verify dependent runtimes in the actual service environment and document legacy repair.

- [x] 1.11 Parse nested login-time LWCR blocks, verify sanitized running/PID/arguments/path evidence, and reject restart/uninstall when missing PID does not prove a stopped process. Record operator-observed daily reboot and Formation round-trip acceptance.

- [x] 1.12 Save the Worker PATH for its next start. Verify atomic publication and retry with both manager definitions, preserved running or stopped state, and refusal of empty filtered PATH.

## 2. Linux Worker

- [x] 2.1 Add session-scoped systemd Worker lifecycle using shared ownership, provider and build evidence; mock command construction, conflicts, partial state, graceful restart, failures and retained uninstall on macOS. Preserve macOS behavior and document journal/linger guidance.
- [ ] 2.2 On a disposable Linux session, compile and verify actual login, late provider delivery, restart, journal failures, uninstall and cleanup without changing daily services. Deferred real-platform acceptance; not covered by macOS mocks.

## 3. Linux server (deferred)

- [ ] 3.1 Implement Linux server paths/configuration, boot-default self-linger, explicit session fallback and bounded retry classification; verify platform-specific authority, readiness, relative SQLite, migration rejection, graceful lifecycle and recovery in disposable users/VMs. Publish server-only documentation and actual boot evidence.

## 4. macOS server (deferred)

- [ ] 4.1 Implement non-root LaunchDaemon and explicit LaunchAgent fallback with narrow administrative instructions; verify ownership, partial-state recovery, no respawn, protected boot configuration, graceful shutdown and no-login boot in a disposable user/VM. Document FileVault/Keychain limits and actual results.

## 5. Verification

- [x] 5.1 Run focused tests and mise run check, strict OpenSpec validation and git diff --check. Record failures/skips and platform-specific closure; do not mark deferred stages complete.


## Current macOS acceptance boundary

The implementation and disposable LaunchAgent fixture are present. See
[the verification record](../../../docs/reviews/worker-autostart-macos.md).
Task 1.4 passed with the actual Worker at `be6374f`, which includes the
[build-identity change](../archive/2026-12-27-identify-prerelease-builds/proposal.md). Revision
`d383211` includes the repository-fixture isolation repair. The review revision passed the full workspace check
(640 passed, 35 skipped), strict validation, targeted checks and the
explicit isolated Worker log-retention test. An operator reported a reboot and login on macOS 27.2 on 2026-12-14.
Herdr 0.9.5 reopened eight Codex windows and one Claude Code window.
Automatic Worker startup, seats, Tasks and result reports recovered without
manually starting Azami. Task 1.11 covers the LWCR status defect observed
during this check. Worker status after a real reboot on the fixed build
remains unverified. Deferred stages remain unchecked.
