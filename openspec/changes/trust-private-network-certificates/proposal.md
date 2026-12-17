# Pair Clients and Workers on private networks

## Why

Give users one approval to add a machine to a deployment, whether it
already trusts a public CA, a Tailscale network (tailnet) endpoint, or a
provisioned private CA.

## What Changes

- **Independent predecessor:** deliver exact-origin private CA import
  for the existing Worker pairing path before private deployments use
  short-code enrollment. Its CA distribution, TLS verification and
  legacy reconnect checks belong to the provisioning work.
- **Short-code first release:** ship thin `azami setup`, single-scope
  registration and explicit combined registration together. Use a
  configured Operator and verified HTTPS. Preserve the protected
  Client and Worker stores, revocation, and existing Team ownership.
- **Later:** tentative TLS, browser approval, first-code, unattended
  bulk registration, cluster management and generic update.

## Capabilities

### New Capabilities

- `local-machine-setup`: Prepare or reconcile selected local integrations
  through one setup command with an optional interactive registration
  handoff. Preserve component install and registration entry points.

### Modified Capabilities

- `server-client`: Enroll by short-code approval over an already verified origin.
- `shared-config`: Store and resolve origin-scoped enrollment trust and
  identify the trust source in configuration diagnostics.
- `worker-connection`: Use shared server approval to join a Worker and
  preserve its authenticated Node binding on reconnect.
- `central-server-deployment`: Gate enrollment after registry restore until continuity is verified.

## Impact

The design and spec deltas cover provisioned trust and the short-code release.
Existing pairing
stays callable until the [two-release retirement conditions](design.md#retire-pre-issued-worker-pairing-in-two-releases)
are met. Ordinary authorization, Worker reconnect, and Server restart
stay on their existing paths.
