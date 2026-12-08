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
  for the interaction and persistent identity, respectively.

The local observations are help and version output. The login sequences
above come from the official documentation. Azami's flow below is a
proposal with its own trust model and no dependency on provider accounts.

## Decisions

### Confirm one pairing session

The client runs one setup command and displays a short comparison code.
An authenticated approval surface identifies the waiting device and the
requested role or scope. The user checks that the codes match and
approves or denies the request. The setup command reports completion
when the server issues the existing scoped credential. Use the same
interaction on public CA, Tailscale, and LAN paths.

Use RFC 8628's separation of public confirmation and device secrets,
limited lifetime, and bounded polling. Keep the server's role checks,
revocation, and protected credential storage. The public short code is
for comparison. Redemption requires the secret of the original pairing
session and the server's authenticated approval.

### Bind the code to the TLS endpoint

Use [`rustls-platform-verifier`](https://docs.rs/rustls-platform-verifier/)
in the shared client for OS-backed trust. When the endpoint is outside
OS trust, the first design option is for the same short-code approval
to establish a pin. No local CA file key is required by this option.

The client and independently trusted approval surface must compare
values derived from the same fresh pairing transcript. Bind the
transcript to the requested HTTPS origin, the server certificate the
client actually observed, and the scoped enrollment session. The
trusted surface must use the local server identity or an already
authenticated view of it. A code supplied by the tentative server or a
truncated fingerprint alone cannot establish trust. Select a reviewed
numeric comparison construction before implementation and verify its
resistance to active interception and replay. Until approval and
verification complete, keep the tentative exchange limited to pairing
and send no operational credential.

Persist the full certificate fingerprint for the exact origin after
successful enrollment. Keep endpoint identity and validity checks on
later HTTPS connections. A different certificate for a pinned origin
requires a new approval. Failed, denied, expired, or mismatched
pairing leaves prior trust and credentials intact. HTTP stays limited
to configured loopback IP literals.

### Keep discovery separate from identity

Setup offers loopback, detected private interface addresses, and manual
entry. Order detected addresses independently of network provider. A
non-loopback listener still requires an explicit choice, TLS, and
authentication. The advertised origin must match the certificate
identity. Finding an address does not establish trust.

## Open questions

- Where should approval occur, on the server's local terminal or on a
  machine that already has an authenticated connection to that server?
- Which reviewed numeric comparison construction and transcript encoding
  meet the trust and usability requirements without adding a second step?
- If a scoped certificate pin proves insufficient for a deployment,
  should a later design add an explicit local CA file or a CA fingerprint
  delivered out of band? Evaluate rotation and local policy before adding
  a key. This is an alternative to the first design, not an extra step.
