# Design

## Context

The v0.0.2 shared client trusts bundled public roots and uses HTTPS
outside loopback. v0.0.3 should make pairing equally simple for a public
CA-backed endpoint, a Tailscale endpoint, and a LAN IP with a private
certificate. Keep one command and one short-code approval across all
three cases.

## Observed CLI behavior and references

- Codex CLI 0.174.0 exposes `--device-auth` in `codex login --help`.
  [Codex authentication](https://developers.openai.com/codex/auth#preferred-device-code-authentication-beta)
  documents opening a browser link, signing in, and entering the one-time
  code. The account or workspace must allow device code login.
- Claude Code 2.1.339 exposes `--claudeai`, `--console`, `--email`, and
  `--sso` in `claude auth login --help`. The
  [Claude Code authentication guide](https://code.claude.com/docs/en/authentication#log-in-to-claude-code)
  documents browser login and a fallback that pastes a code from the
  browser into the terminal. Neither the help nor that guide establishes
  a Codex-style device-code grant for Claude Code.
- [RFC 8628, sections 3.2–3.5](https://www.rfc-editor.org/rfc/rfc8628.html#section-3.2)
  separates a user-visible confirmation code from the device's secret and
  specifies pending, denial, expiry, and polling backoff.
- [Syncthing's device identity](https://docs.syncthing.net/users/security)
  uses a full certificate fingerprint. [Bluetooth Numeric Comparison](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core-60/out/en/architecture%2C-change-history%2C-and-conventions/architecture.html)
  demonstrates the short comparison interaction. These are precedents
  for persistent identity and the short-code interaction, respectively.

The local observations are help and version output. The login sequences
above come from the official documentation. Azami's flow below is a
proposal with its own trust model and no dependency on provider accounts.

## Decisions

### Enter one code and let the server authorize pairing

A new Client runs `azami login <server>`. A Worker runs
`azami worker join <server>`. Both use the same enrollment flow and
display a short code. Enter the code on the server's Web UI approval
screen or through an authenticated `azami approve <code>` session.
The approval entry point identifies the waiting device and its requested
scope. The server alone decides and records whether to authorize the
request.

A v0.0.3 deployment has one [Operator](../../../CONTEXT.md) who manages
deployment enrollment and owns the Runs they start. The server checks
enrollment approval permission through both approval surfaces. Run
ownership alone does not grant that permission.

The Operator approves the same short code to add another Client device
to their own identity. The server grants only scope the Operator may
delegate. Workers receive Worker scope under the shared enrollment flow.
Worker and Member credentials cannot approve either kind of request.
On success, the original device receives its scoped credential. Use
the same interaction on public CA, Tailscale, and LAN paths.

Use RFC 8628's separation of the human-entered code and the device secret,
limited lifetime, and bounded polling. The short code identifies an
attempt for approval. Redemption requires the original device secret
and the recorded authorization. Pairing lifetime and polling cadence
govern the whole interaction. Each poll is a separate request using
the existing shared client deadline and retry policy.

### Upgrade an existing deployment

Keep configured static Client and Worker token hashes valid with their
v0.0.2 permissions. Treat the existing Client token as the single
deployment Operator. An existing deployment skips first-Operator
bootstrap and clients and Workers can continue without re-pairing.
Preserve existing Run ownership.

### Bootstrap the first Operator on a new deployment

For a new deployment with no Operator, the startup log instructs the
deployer to run `azami server first-code` on the server host. Only a
person with access to the server data directory can retrieve the
one-time secret. For Compose, the equivalent is
`docker compose exec server azami server first-code`.
Keep the secret out of startup logs and forwarded diagnostics.
Use the code to authorize the first Operator enrollment and consume it
in the same transaction. Expire unused codes and invalidate them on
restart. Stop issuing them after the first Operator is enrolled.

### Bind the code to the TLS endpoint

Use [`rustls-platform-verifier`](https://docs.rs/rustls-platform-verifier/)
in the shared client for OS-backed trust. When the endpoint is outside
OS trust, the first design option is for the same short-code approval
to establish a pin. No local CA file key is required by this option.

The new device derives its displayed code using the server certificate
it observed in TLS. The server checks the entered code against its own
certificate and the same fresh enrollment attempt before recording
approval. Bind the code to the HTTPS origin, certificate fingerprint,
requested scope, and attempt. A code supplied by the tentative peer or
a truncated certificate fingerprint alone cannot establish trust.
Choose a reviewed construction and verify its resistance to active
interception, guessing, and replay before enabling private pairing.
Until verification and approval complete, limit the tentative exchange
to pairing and send no operational credential.

Design estimates are eight unambiguous base32 characters, a five-minute
lifetime, and at most five failed approvals per attempt, with a
server-wide limit as well. Confirm these values and the exact fingerprint
binding during the security review. The bootstrap code is a separate
one-time secret.

The enrollment store persists the full certificate fingerprint with the
credential after successful enrollment. The resolver reads it for the
exact origin and hands the scoped trust to the shared client. Config
explain can name the trust source without exposing either credential
material or the bootstrap code. An enrolled pin takes precedence over OS trust for its origin. Later
HTTPS connections verify endpoint identity and certificate validity.
A different certificate for a pinned origin requires explicit
re-pairing. Ordinary requests fail on a pin mismatch. Only a fresh
pairing attempt may open the tentative connection, and it replaces
the saved pin only after successful enrollment. Re-pairing a Worker
keeps its authenticated Node identity. Successful re-pairing replaces
the pin and device credential and revokes the superseded device
credential. Failed, denied, expired, or mismatched pairing leaves
prior trust and credentials intact. HTTP stays limited
to configured loopback IP literals.

### Keep discovery separate from identity

Setup offers loopback, detected private interface addresses, and manual
entry. Order detected addresses independently of network provider. A
non-loopback listener still requires an explicit choice, TLS, and
authentication. The advertised origin must match the certificate
identity. Finding an address does not establish trust.

## Open questions

- How should a deployment eventually retire a shared legacy token and
  handle outstanding v0.0.2 pairing inputs?
- How should a Worker prove continuity of its Node identity during
  re-pairing without sending credentials on the tentative connection?
- How should a deployer retrieve a new bootstrap code after expiry,
  and how should a browser establish trust for private Web UI approval?
- Should installations without usable platform roots have a bundled
  root fallback, and how should pin mismatch guide users to the
  appropriate re-pairing command?
- What authorization model should support multiple Operators in a
  later release?

- Which reviewed code construction and transcript encoding provide a
  short entry step while binding the server certificate and the attempt?
- Should a later release support pre-issued join keys for batches of
  unattended Workers? The initial flow requires Operator approval for
  each Worker.
