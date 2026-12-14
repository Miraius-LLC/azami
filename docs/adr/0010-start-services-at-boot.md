# 0010 — Start services at boot

## Status

Proposed. This record defines the intended policy; it does not make the
service-management commands available before implementation.

## Context

A central server must recover after a machine restart without requiring an
Operator to log in or keep a terminal open. Service registration can require
administrative authority even though the server itself does not need it.

## Decision

- Default managed server installation to startup at boot without a user
  login, using systemd on Linux and launchd on macOS. Report unmet platform
  prerequisites; never silently substitute login-only startup.
- Run the server as a non-root account. Keep protected configuration and
  deployment data accessible to that account without interactive login.
  Boot startup does not bypass encrypted-volume unlock requirements.
- Keep Azami unprivileged. Azami never invokes sudo or installs a privileged
  helper. When system registration or control requires administrative
  authority, show the narrowly scoped operating-system actions for a person
  to review and perform, and verify their completion before reporting success.
- Manage only registrations explicitly created and recognized by Azami.
  Do not adopt containers, custom service definitions or unrelated processes.
  Removing a registration preserves deployment data and credentials.
- Keep Worker startup separate: its agent and terminal dependencies belong
  to the user session. Server boot support must not depend on Worker service
  installation.

The [service-autostart proposal](../../openspec/changes/autostart-services/proposal.md)
owns command forms, platform configuration, recovery limits, administrative
steps and staged acceptance. Foreground execution and existing deployment
methods retain their contracts.

## Alternatives

- **Login-only server startup by default.** It leaves the central service
  unavailable after an unattended restart. It may be an explicit alternative,
  but must not be an automatic fallback.
- **Run the server or Azami installer as root.** This gives application and
  configuration handling more authority than they need. Separate privileged
  operating-system registration from non-root server execution instead.
- **Invoke sudo automatically or add a privileged helper.** This expands
  Azami's authority and maintenance surface. Explicit administrative actions
  preserve the user's control over system changes.
- **Adopt existing containers and custom units.** Ownership and configuration
  intent cannot be inferred safely. Keep those deployment methods independent.

## Consequences

Installation may require a separate administrative step and boot-accessible
files. Status must distinguish registration, process state and readiness, and
must expose incomplete setup. Platform deliveries may be staged independently;
unsupported behavior must remain explicit until verified and implemented.
