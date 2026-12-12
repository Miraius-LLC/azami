# Verify a Member's local pane and session

A Worker can check the expected pane and session against a fresh provider
snapshot before issuing or recovering a Member credential. The check reads
the provider's structured observations without submitting input. The
authenticated request and the server's current binding still constrain
credential issuance and use.

## Verification

```sh
cargo test --locked -p azami-worker --test observations
```

The fixture supplies a matching session, a replacement in the same pane,
the expected session in an unrelated pane, an absent pane, a pane without
a session, and duplicate pane records. Only one exact match is sufficient
evidence. A provider failure is distinct from a verified mismatch.

The two binding cases failed to compile before the verifier was added.
The Worker observation suite then passed five tests.

Credential issuance, expiry, and server-side verification require the
end-to-end Member credential flow. This fixture measures neither provider
round-trip latency nor recovery latency.

## Server-side checks

```sh
cargo test --locked -p azami-server --test credential_boundaries
cargo test --locked -p azami-server deployment_overrides_credential_lifetimes_within_the_bounds
```

The server fixture passed four cases covering Operator-only management,
single-use pairing with origin and scope checks, Member authorization
with expiry and binding replacement, and repository reads limited to an
active seat and the deployment exclusion policy. It uses an explicit monotonic time
and in-memory observation projections. A deployment parsing test passed
for bounded overrides, including rejection of zero and an excessive
lifetime. These tests establish the authorization state transitions.

The Worker also verifies the local binding before requesting credential
recovery. The fixture confirms that a replaced session causes no request.
The server keeps only the digest of the credential and checks expiry and
the current seat when the bearer is presented. The fixture uses the server issuance function, which obtains randomness
from the operating system.
It checks that an unknown or expired credential is rejected,
recovery retains the same seat, and replacement before issuance prevents
a credential from being issued. Live transport and registration persistence
remain part of the Worker connection implementation.
