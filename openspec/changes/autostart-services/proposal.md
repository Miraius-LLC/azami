# Proposal

## Why

Worker login startup needs an explicit, inspectable lifecycle that
preserves deployment state and leaves existing services alone. macOS and
Linux Workers now use the enrolled Node lifecycle. Server service
installation remains a separate proposal.

## What Changes

- Manage the macOS and Linux login Worker with `azami node add SERVER`,
  `azami node show`, `azami worker restart`, and `azami node delete`.
  Keep foreground start and Server inspection available.
- Default server installation to boot without login: Linux user unit plus self-linger, or macOS LaunchDaemon with non-root UserName. Provide --at-login as explicit fallback; Worker remains login-scoped. Show limited administrative OS commands where needed instead of running Azami as root.
- Resolve and preview configuration, working-directory and invocation executable defaults; require overrides only when ambiguous, preserve edits and data, and explain partial failures.
- Expose registration, process and readiness/connection states separately, with running-build evidence and log commands.
- For an enabled Herdr adapter, verify and save the selected endpoint in
  the owned Worker registration. Wait for late Herdr startup and reconnect
  at the saved path. Guide an explicit restart when the path changes.
- Keep platform acceptance separate for each Worker and proposed Server
  service workflow.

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
