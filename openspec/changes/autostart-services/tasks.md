# Tasks

## 1. macOS Worker

- [ ] Verify Worker status and ownership after a real reboot on the fixed build. Use the [macOS service record](../../../docs/reviews/worker-autostart-macos.md).

## 2. Linux Worker

- [ ] 2.2 On a disposable Linux session, compile and verify actual login, late provider delivery, restart, journal failures, uninstall and cleanup without changing daily services. Deferred real-platform acceptance; not covered by macOS mocks.

## 3. Linux server (deferred)

- [ ] 3.1 Implement Linux server paths/configuration, boot-default self-linger, explicit session fallback and bounded retry classification; verify platform-specific authority, readiness, relative SQLite, migration rejection, graceful lifecycle and recovery in disposable users/VMs. Publish server-only documentation and actual boot evidence.

## 4. macOS server (deferred)

- [ ] 4.1 Implement non-root LaunchDaemon and explicit LaunchAgent fallback with narrow administrative instructions; verify ownership, partial-state recovery, no respawn, protected boot configuration, graceful shutdown and no-login boot in a disposable user/VM. Document FileVault/Keychain limits and actual results.
