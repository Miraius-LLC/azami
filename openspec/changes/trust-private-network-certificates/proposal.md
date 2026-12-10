# Pair Clients and Workers on private networks

First delivery: v0.0.3. The short-code flow is a follow-up.

## Why

Enrollment should be as easy on a LAN IP as it is at a public CA-backed
endpoint. Today the shared client uses bundled public roots and remote
connections require TLS. The first delivery lets a Worker reach a private
HTTPS server directly. The follow-up brings trust establishment into
the one-time pairing interaction.

## What Changes

### First delivery: Private CA trust for Workers

- Guide the Operator through exporting a trust package from azami's
  configured private CA and HTTPS origin. Guide the Worker operator
  through importing it after transfer through a trusted channel. The CLI
  identifies the configured CA and manages the saved trust so users have
  a documented path from export to join without locating certificate
  files by hand. The package carries the public CA certificate and its
  exact HTTPS origin. Keep the CA private key on the signing side.
- Apply the provisioned CA only to its exact HTTPS origin, including the
  port. The shared client verifies the certificate chain, server
  identity, and validity before sending credentials. Keep the existing
  public-root and loopback behavior for other endpoints.
- Keep the existing Worker pairing, join, and revoke commands. The
  Operator uses their existing Client token to issue the single-use
  pairing input. The joining Worker uses that input over verified HTTPS
  and saves the issued Worker credential in the existing protected
  store. The Operator keeps their token on their own device.
- Verify that a Worker can join directly over private HTTPS, report
  observations, and reconnect as the same authenticated Node after
  restarting.

### Follow-up: Short-code enrollment and certificate pins

- Give Clients and Workers one enrollment flow, a short code to enter
  at a trusted approval surface, and an explicit completion result.
  Let the server own authorization and bootstrap the first Operator
  with a one-time code retrieved on the server host.
- Use OS trust for ordinary HTTPS. For an endpoint outside that trust,
  tie the same pairing approval to a verified server certificate pin
  stored for that origin.
- Treat LAN IPs, private DNS names, and overlays such as Tailscale alike
  and offer detected private interface addresses at setup.

## Capabilities

### Modified Capabilities

The first delivery adds origin-scoped CA trust to the shared client and
configuration used for Worker enrollment. The follow-up covers these
capabilities in full.

- `server-client`: Enroll using a short-code approval and establish
  origin-specific certificate trust during that interaction.
- `shared-config`: Store and resolve origin-scoped enrollment trust and
  identify the trust source in configuration diagnostics.
- `worker-connection`: Use shared server approval to join a Worker and
  preserve its authenticated Node binding on reconnect.
- `central-server-deployment`: Bootstrap the first Operator and
  offer provider-neutral listen address candidates during setup.

## Impact

The shared client owns TLS verification. The first delivery leaves
credential issuance and scope with existing Worker enrollment. It
preserves revocation, origin checks, existing static token permissions,
and Run ownership. Only the follow-up introduces replacement of the
pre-issued pairing input with short-code approval for Clients and Workers.
Enable private short-code pairing after security review of the certificate
binding. The design and spec deltas in this change describe that follow-up.
Reconcile the first-delivery requirements with the existing specs before
implementing them.
