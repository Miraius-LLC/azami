# Pair Clients and Workers on private networks

Target release: v0.0.3.

## Why

Enrollment should be as easy on a LAN IP as it is at a public CA-backed
endpoint. Today the shared client uses bundled public roots and remote
connections require TLS. Trusting a private certificate should be part
of the one-time pairing interaction.

## What Changes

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

- `server-client`: Enroll using a short-code approval and establish
  origin-specific certificate trust during that interaction.
- `shared-config`: Store and resolve origin-scoped enrollment trust and
  identify the trust source in configuration diagnostics.
- `worker-connection`: Use shared server approval to join a Worker and
  preserve its authenticated Node binding on reconnect.
- `central-server-deployment`: Bootstrap the first Operator and
  offer provider-neutral listen address candidates during setup.

## Impact

The shared client owns TLS verification. Setup and server enrollment own
pairing approval and scoped credential issuance. In v0.0.3 short-code
approval replaces presentation of a pre-issued pairing input for both
Clients and Workers. Preserve origin and scope checks, revocation, and
protected credential storage. An upgrade keeps existing static token
permissions and Run ownership. Existing deployments skip bootstrap.
