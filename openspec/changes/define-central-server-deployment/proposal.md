# Proposal

## Why

The central server needs a repeatable installation path that gives operators
the same configuration, health, and data guarantees in a container and as a
system service. A shared deployment contract also makes the steps for keeping
the server and its ledger across upgrades explicit.

## What Changes

- Make Docker the primary deployment path using `apps/azami/Dockerfile` and
  `deploy/compose.yaml`. Support direct installation with a systemd unit as the
  secondary path.
- Give both paths one server command, one TOML configuration with an environment
  overlay, and a common contract for health, ports, logs, and service identity.
- Require API authentication and terminate TLS in Azami on non-loopback API
  listeners. Give both deployment paths a separate loopback-only health
  listener with its own configurable port. Compose uses that listener for
  its healthcheck. Prometheus scrapes readiness and ledger probe metrics there.
- Package the server and all of its runtime dependencies in the image. The
  host supplies a container runtime. The deployment supplies configuration
  and credentials through the environment and configuration inputs.
- Keep containers stateless with an external PostgreSQL ledger. Use the
  runtime-provided port when present, bound graceful shutdown, and let Workers
  and clients reconnect after replacement.
- Keep schema upgrades forward-only and preserve the previous version's
  ability to use the upgraded schema so an image rollback can reuse the ledger.
- **BREAKING** Replace the current `azami serve` entry point with `azami server start`
  in the supported deployment instructions.

## Capabilities

### New Capabilities

- `central-server-deployment` covers installation, service configuration,
  health, migrations, and durable storage for the central server.

### Modified Capabilities

None.

## Impact

Implementation will affect the `azami` CLI startup path, the server's
configuration and health surface, storage initialization, Docker artifacts,
and systemd packaging.

## Open Questions

- Should Azami accept h2c behind a TLS-terminating proxy? Decide after
  measuring gRPC traffic through a proxy on a VM.
