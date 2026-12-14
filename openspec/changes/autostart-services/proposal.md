# Proposal

## Why

Server deployment currently requires keeping a foreground terminal or writing a service definition by hand. Daily develop builds and Worker login startup need an explicit, inspectable lifecycle that preserves deployment state and does not take over existing services.

## What Changes

- Add `server install/status/restart/uninstall`, followed independently by `worker install/status/restart/uninstall`, under Advanced. Keep foreground start and server check-ready unchanged.
- Default server installation to boot without login: Linux user unit plus self-linger, or macOS LaunchDaemon with non-root UserName. Provide --at-login as explicit fallback; Worker remains login-scoped. Show limited administrative OS commands where needed instead of running Azami as root.
- Resolve and preview configuration, working-directory and invocation executable defaults; require overrides only when ambiguous, preserve edits and data, and explain partial failures.
- Expose registration, process and readiness/connection states separately, with running-build evidence and log commands.
- Resolve, verify and preview the active Herdr socket during Worker install using existing precedence, then persist its non-secret path for login startup without environment exports. Refuse missing or ambiguous endpoints; wait for late Herdr startup, reconnect at the saved path and guide reinstallation when it changes.
- Ship Linux server first, macOS server second, and Worker enrollment/provider integration third. Each stage has separate platform acceptance.

## Capabilities

### New Capabilities

- `service-autostart`: Owned boot/session service installation, observation, restart, and removal for server and Worker.

### Modified Capabilities

None. Existing deployment, credential, migration and foreground shutdown contracts remain authoritative.

## Impact

CLI/clap, platform service adapters, safe rendering and ownership metadata, localized typed failures, deployment documentation, and isolated OS acceptance tests. Add managed-launch exit classification for bounded Linux retries, excluding port/migration/configuration failures; macOS initially has no crash respawn. No new RPC, Ledger event, migration or credential format. Requires the noun CLI cutover; running-build evidence reuses identify-prerelease-builds. Existing containers and custom services remain manually managed. TODO gains a server stage and ties the existing Worker item to this change.
