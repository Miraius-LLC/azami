# Proposal

## Why

Worker login startup currently requires keeping a foreground terminal or writing a service definition by hand. Daily develop builds and Worker login startup need an explicit, inspectable lifecycle that preserves deployment state and does not take over existing services.

## What Changes

- Add macOS `worker install/status/restart/uninstall` first, followed by Linux Worker, Linux server, and macOS server actions under Advanced. Keep foreground start and server check-ready unchanged.
- Default server installation to boot without login: Linux user unit plus self-linger, or macOS LaunchDaemon with non-root UserName. Provide --at-login as explicit fallback; Worker remains login-scoped. Show limited administrative OS commands where needed instead of running Azami as root.
- Resolve and preview configuration, working-directory and invocation executable defaults; require overrides only when ambiguous, preserve edits and data, and explain partial failures.
- Expose registration, process and readiness/connection states separately, with running-build evidence and log commands.
- Resolve, verify and preview the active Herdr socket during Worker install using existing precedence, then persist its non-secret path for login startup without environment exports. Refuse missing or ambiguous endpoints; wait for late Herdr startup, reconnect at the saved path and guide reinstallation when it changes.
- Ship macOS Worker first, Linux Worker second, Linux server third, and macOS server fourth. Build only the shared pieces needed by the first stage. Each stage has separate platform acceptance.

## Capabilities

### New Capabilities

- `service-autostart`: Owned boot/session service installation, observation, restart, and removal for server and Worker.

### Modified Capabilities

None. Existing deployment, credential, migration and foreground shutdown contracts remain authoritative.

## Impact

CLI/clap, platform service adapters, safe rendering and ownership metadata, localized typed failures, deployment documentation, and isolated OS acceptance tests. Add managed-launch exit classification for bounded Linux retries, excluding port/migration/configuration failures; macOS initially has no crash respawn. No new RPC, Ledger event, migration or credential format. Preserves current foreground command spelling; running-build evidence reuses identify-prerelease-builds. Existing containers and custom services remain manually managed. TODO records the four delivery stages in Worker-first order.

## Native delivery environment correction

Worker install on macOS and Linux preserves the installer's absolute PATH
entries so native delivery can locate Codex and its runtime dependencies.
Repeat install saves PATH for the next Worker start, including for older
minimal-PATH records. A running Worker can apply it with an explicit restart. Install/status report Codex
availability using the saved service environment, in human and JSON output.
A missing native executable warns without blocking registration. Deferred
Delivery retry behavior is outside this correction.
