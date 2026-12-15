# 0012 — Shared Formation command entry

## Status

Proposed for [share-formation-command-entry](../../openspec/changes/share-formation-command-entry/proposal.md).
The project owner selected admission inside the command's write transaction.

## Context

Registration, seat placement, Team lifecycle and Worker observation
can change between authentication and execution. A returning seat can
have the same Member, Role and pane/session tuple. Worker generation
and binding revision describe observation, while the Ledger describes
the placement. Shared entry must preserve both sources of authority.
[ADR 0003](0003-protocol-transport-and-auth.md),
[ADR 0004](0004-delivery-and-state.md),
[ADR 0005](0005-storage-and-speed.md),
[ADR 0011](0011-seated-run-authority.md).

## Decision

### Trusted inputs and revocation

Authenticate the Worker at the configured Server origin against the
durable registration that determines its Node. The Server validates
the current admitted Worker observation against the invocation's
claims. The CLI separately runs its own host-provider checks before
preparation and after receiving it. The Server's authority never
depends on attestation of that client-side action. Team, Member and
Task selectors express intent. Explicit Operator authority uses the
existing Operator credential and has a distinct route policy.

Derive each seat's placement identity from the committed Event that
placed that Member in that Team. Bind it alongside the Worker identity,
generation/revision and eligible context at preparation. Compare it
at admission and at the read or write decision. On withdrawal the
placement ends, even if the same tuple later returns. Unrelated
Events leave it unchanged. Obtain the same identity from legacy
Event replay and current writes without a storage format change.

Read decisions, including existing wait readers, check current
registration and seat authority in the snapshot that authorizes
the data and check live observation before return. A registration
revocation from another Server can invalidate authority before a
locally observed disconnect.

Member writes acquire the writer fence at preparation and execution.
At execution the storage-owned `admit_member_write_in_transaction`
operation checks durable registration and placement after the lock.
It calls back synchronously into the Server for live observation and
proof consumption. The callback has no database access or transaction
handle. That same transaction retains domain validation, replay, Event
activation, append and the final live veto before commit. Admission has
no independent commit or third writer acquisition.

### Lifetime and command identity

Issue opaque single-use proof scoped to the origin, issuer, Worker,
placement, binding, normalized invocation and Command ID when
applicable. Store it only on its issuer and treat it as a secret.
Apply the [specification's expiry](../../openspec/changes/share-formation-command-entry/specs/formation-command-entry/spec.md#requirement-admit-only-current-single-use-proof)
on the issuer's monotonic clock at consumption. Keep outstanding
state bounded. Once consumed, the proof grants no durable outcome
and stays spent even on rollback. Record proof consumption separately
from confirmed rejection, rollback, commit, replay or unknown commit.
Correlate by invocation without exposing proof values or payloads.
Keep the scoped reader's separate lifetime and require current checks
on every page.

Pin the parsed, versioned command intent and resolved selectors before
sending a mutation. On possible dispatch, reconcile with fresh
authority and the original Command ID and intent. Use the retained
invocation inputs, original explicit inputs, or an authorized matching
committed range. If evidence cannot identify the original target or
intent, return an unknown outcome without inferring another target.
Normalization for the wire proof does not change the durable intent
match or recorded representation.

### Mixed versions and rollback

Version entry independently of Ledger schema and Events. Select the
new path for the actual issuer after positive negotiation. Keep legacy
routes for preceding compatible peers and allow fallback only on
confirmed lack of support before dispatch. A refusal, missing proof or
uncertain execution is distinct from capability absence. Issuer-local
proof from a replaced process is unusable. Retry with fresh proof and
the original intent where it is known.

Add Prepare and Execute to the existing `WorkerService`. Its method
dispatcher gives preceding Servers an explicit unsupported-method
response. Confirm capability absence with the existing authenticated
Handshake after Unimplemented. Authentication failures retain their
meaning. Current peers use the preparation response for negotiation
and dispatch in the second RPC.

Message uses the shared entry with matching CLI and Server builds. The
first RPC for a fresh send stores its destination and Command ID in the
same transaction that selects the verified sender. The second consumes
proof and submits under the Message writer fence. Once issued to the CLI,
the Command ID stays fixed across renewal and reconciliation. Message
has no compatibility route through a dedicated RPC.

Land shared entry before the optional batched wait capability. The
issuing Server advertises support and maximum visits in the shared
prepare response. Existing peers retain singleton reads. Renegotiate
for a new issuer and preserve the pinned scope and cursors.

Retain the preceding compatible binary and a restorable configuration
and Ledger backup. Drain or classify pending writes before retiring
the new route and retain nonsecret reconciliation inputs. Use the
preceding Server on the current compatible Ledger; an actual restore
is a recovery operation. Keep Event codecs, activation, retention and
Command ID resolution unchanged.

## Alternatives and consequences

We rejected a separate write-admission transaction. It offers a simple
transaction boundary but requires a third writer acquisition and leaves
a gap that the write must cover by repeating current-authority checks.
The chosen design keeps the post-lock read, admission decision and
confirmed commit separately observable within the write transaction.

Representative SQL budgets and shared storage instrumentation guide
reductions. Small reusable reads preserve parity across engines and
make safe extra reads reviewable.
