# 0012 — Shared Formation command entry

## Status

Proposed for
[share-formation-command-entry](../../openspec/changes/share-formation-command-entry/proposal.md).

## Context

Formation calls repeatedly establish deployment, Worker and Member
authority. A short-lived credential proves a previously verified
binding. Registration, role, Team lifecycle and observation can change
before execution, including changes with no new Team Event. Shared
entry must preserve [seated authority](0011-seated-run-authority.md),
[protocol trust](0003-protocol-transport-and-auth.md),
[Delivery ordering](0004-delivery-and-state.md), and
[storage compatibility](0005-storage-and-speed.md).

## Decision

### Trusted inputs

Use the configured Server origin and existing protected transport and
credential storage. Authenticate the Worker against the durable
registration for that origin. The registration determines the Node.
The current admitted Worker's observation and local host-provider
checks establish the pane/session, connection generation and binding
revision. Caller-provided Team, Member, Task, role and observation
fields are selectors or claims to verify. They do not grant authority.
Use explicit Operator authority only with the existing Operator
credential. Reject an unauthorized Member without falling back to an
Operator or a different seat.

One preparation followed by proof-bearing command admission is the
shared Member boundary. Verify the candidate set and live observation
when preparing. Close the transaction before obtaining fresh local
observation. The issuing Server then repeats the authoritative checks
under the writer fence, checks the complete candidate set where
necessary, and consumes proof once. Dispatch through typed command
routes and scope policies. Command intent and, for mutations, the
resolved actor, target and Command ID stay pinned. Reads authorize
their view at the applicable current read point. Writes revalidate
under the existing writer lock and retain their final live veto before
durable effect.

### Lifetime and revocation

Use opaque, unguessable proof stored only on the issuing Server, reusing
the existing protected credential handling. Bind it to
the deployment origin, issuer, Worker registration, pane/session,
generation and binding revision, eligible actor context(s) and route
scope, including the Command ID for a mutation. Handle it as a secret
in transport, never in output, error details or diagnostic traces.
Scope preparation to one invocation. The expiry is set on the
issuer's monotonic clock and is at most the smaller of 30 seconds and
the configured Member credential TTL. The client obeys its own
existing deadline. It can stop earlier and cannot extend the proof's
expiry. Evict expired preparations and bound outstanding state.
Keep the existing issued-credential lifetime for the legacy path and
the scoped report reader. Reader continuation rechecks current
authority and the local binding, and renews for the same actor.

Reject on expiry, reuse, issuer loss, Worker revocation or replacement,
seat or session change, changed role, Team closure outside the allowed
ended-coordinator status scope, or lost or outdated observation. Apply
current checks on admission and at the operation's authority decision:
expiry alone does not implement revocation. Maintain existing locks,
Event activation and Delivery admission/cancellation order. Proof
consumption grants no durable outcome. A lost response after possible
dispatch requires fresh authority and the same Command ID and intent
for reconciliation, with no new actor, target or ID selected.

### Mixed versions and rollback

Version the entry capability independently of the Ledger. New Servers
retain the existing routes. Negotiation for the actual issuing Server
selects shared entry only when it supports the protocol and can verify
the Worker's evidence. Use the legacy path only for a confirmed
compatibility decision before dispatch. No downgrade on auth rejection,
proof loss or uncertain mutation. An issuer-local challenge has no
authority on another Server, including after restart. If the client
needs fresh preparation, keep its original selection and Command ID
when execution might have occurred.

Roll out Server support first. Old clients and Workers continue to use
supported legacy behavior. Rollback can discard the temporary proof
state. Ledger schema, Event codecs, version gates and the Command ID
record do not change. Keep legacy reads and retry behavior available
through the preceding compatible release window.

## Alternatives and consequences

Keeping the separate paths preserves duplicate reads and spreads new
entry rules across commands. A reusable ticket or a one-request proof
would need equivalent evidence for revocation, process replacement
and mixed versions. A large command-specific SQL statement or stored
procedure moves policy across adapters and requires parallel changes
for SQLite and PostgreSQL. The two-step entry shares the policy while
keeping distinct lock, authority and commit decisions visible.

Fresh entry still requires two protected checks. Representative
query counts guide improvement and allow additional reads where
needed for correctness or maintainability. Changes to pool behavior,
read projections or Event activation are separate decisions. Verify
authority, failure recovery and preceding-version parity before
drawing performance conclusions.
