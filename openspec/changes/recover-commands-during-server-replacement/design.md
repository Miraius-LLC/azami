# Design

## Stage 1 — Recover commands across a short interruption

Stage 1 is independently implementable and testable with the existing Event
activation policy. Keep a single serving Server, stable origin, and the
existing enrollment. Resolve the existing monotonic command deadline once
at CLI entry and pass its remaining time through preparation, dispatch,
reads and reconciliation. Keep the configured unary defaults (10 seconds
or 30 seconds for replay-eligible calls). For `task wait`, preserve its
overall timeout and cap each unary step by the smaller remaining budget.
A reconnect, new page or fresh credential never resets the overall deadline.
The Server announces each report reader's lifetime when opening it.
Bound the read, including a held poll, using that lifetime measured from
before the open request. At the bound, prepare again for the pinned seat.
This works even when the Server prunes expired readers without keeping
their expiration records.

| Operation or evidence | Recovery |
| --- | --- |
| Proven unsent request or typed transient refusal before execution | Retry within the original deadline with the same authority, input and Command ID. A generic 503 or lost reply does not establish that a write was unsent. |
| Transient failure or lost reply from a read | Resume at the same authority, target and first unconfirmed cursor. Keep accepted pages and completed targets. A replacement reader must not cause a duplicate page, skip an unseen item, or reset a wait. |
| Write with a possibly lost result | For create/write, use existing Formation Entry reconcile-only preparation and execution to read and validate the recorded command. Return the matching result. Conflict remains a conflict, and an empty or inaccessible record remains uncertain. A lookup-only invocation stays read-only. Follow settle-unknown-writes for an exact repeat of an eligible write already attempted in this invocation. Other writes keep their existing authoritative lookup if available, otherwise report uncertainty. |
| Authority, binding, configuration, TLS verification or protocol refusal | Fail immediately and preserve the existing diagnostic. |

Apply this boundary to every Formation dispatch entry. Cover shared
create/write/read preparation, wait continuation, list/show with multiple
eligible seats, and direct Operator reads, including Operator `team show`.
Pin the resolved Team, Member, placement Event, Node, pane, session, target,
and cursor for each selected scope. Pin the whole authorized seat set for a
multi-seat read. Explicit Operator calls keep Operator authority.
Before any implicit selection succeeds, its normal selection rules apply.
Recovery of an established selection never searches for a different actor.
Formation preparation issues only a scoped proof and cannot dispatch the
command. The client may retry a temporary infrastructure failure while
preparing or determining capability support, subject to the same deadline.
The Member credential exchange has the same pre-dispatch boundary. Retry
from preparation with the same binding so no exchange reuses a proof.
On a generic binding rejection from that exchange, prepare once more
within the original deadline. The Server keeps issuing credentials only
after validating a fresh proof against the current seat and observation.
Return a definitive refusal of the new preparation or exchange as usual.
For an active Result wait, distinguish missing Worker observations after
the Ledger confirms the reader's seat. Reopen the reader through the existing
retry path when observations return.
Replace the Report execution loop that repeats on generic `Unavailable`
with proven pre-execution recovery or reconcile-only mode. Preserve the
original target, intent and stdin. Reconciliation has no new generic RPC.

### Distinguish missing observation from rejected authority

On the authenticated Worker path, move the transient classification
after the existing Ledger eligibility and authorization checks. In one
Ledger view, verify the original seat and placement Event and the applicable
operation authority (including Coordinator-only create and Task ownership
for write). Give any known session or binding mismatch precedence.
Only an otherwise authorized operation whose observation alone is missing
or stale receives the typed transient pre-execution result. On a legacy
fallback, seat discovery may wait on that same typed result after verifying
the Worker and a matching active seat. A known mismatch or an unverified
seat remains a refusal. A changed seat,
revoked Worker, denied operation or opaque proof remains an immediate refusal.

For the shared Formation entry, keep the original issuer identity from the
invocation's authenticated preparation response. Reprepare across an issuer
change only with positive evidence from the same authenticated Worker/origin
and proof that the request stopped before execution. One option is an opaque
Server incarnation
returned on authenticated preparation and on the pre-execution rejection
path. The client compares the two authenticated responses for its own
pinned preparation. A caller-provided incarnation, an unknown proof, or
generic `client_member_credential_rejected` alone is insufficient.
The issuer marker grants no authority and stays out of diagnostics. If
dispatch is uncertain, use reconcile-only. Test a genuine issuer change
and rejection with forged, missing and unknown proof evidence.

### Close admission before ending Worker streams

On intentional shutdown, the API returns the existing typed
Ledger-reader-unavailable response to new commands and Worker
connections before authentication or command dispatch. Already admitted
unary requests finish against their current Worker observation, within
the existing drain deadline. Heartbeat, observation and delivery
completion on existing Worker generations remain available during
that interval. End Worker streams after admitted requests finish or
the original budget expires. An outstanding Task wait is a client
poll loop. Each page is a bounded request, and a later page can wait
on the typed refusal with its cursor intact. Preserve uncertainty for
any possibly dispatched write when the grace expires.

### Keep ordinary recovery quiet

Show one localized line on interactive text stderr if the Server response
is still pending after one second. This includes the first request and
recovery or reconciliation. For `task wait`, time only active query and
preparation phases. Idle Result polling, short requests, JSON, pipes and
other noninteractive calls stay quiet until the final result or diagnostic.
A wait that expires on the reader gate keeps that typed reason. Preserve
machine output, retry safety and the original command identity.

### Measure the Worker boundaries separately

Record disconnect detection, new subscription, new-generation snapshot
acceptance, seat re-verification, and durable Receipt recording separately.
Verify a held hook receives a local durable acknowledgement within the
existing 900 ms budget during the interruption. Independently verify
one forwarded Ledger Receipt after recovery using the original IDs.
The earlier trial measured reconnect, and did not time acceptance of
the first observation.

Measure an immediate first retry after loss of a healthy connection and
fresh provider snapshot acquisition in parallel with reconnect as small
latency candidates. Keep normal backoff after that first attempt and
during long outages. Discard expired or invalidated prefetched observations.
Input remains gated on acceptance of a current snapshot for the new
generation. Select either improvement using the measured stages.

### Stage 1 acceptance

Repeat the [active-work trial](../../../docs/experiments/server/develop-server-swap.md#revisit-conditions)
on disposable PostgreSQL 19/SCRAM with at least five same-build Server
swaps per transport, on local HTTP and remote verified HTTPS. Keep
Workers and Teams active. Exercise create/write/read/wait,
list/show (including multi-seat and Operator cases), and hook intake.
Require zero failed commands, duplicate or missing effects, or manual
recovery in the routine cohorts. Inject lost read replies and continued
pages, lost write replies after COMMIT, pending Results, and interruption
between preparation and execution. Record stages and retain failed runs.
Test long outage, genuine authority refusal and unknown write outcomes
separately. Use the currently approved fallback policy for this stage.

v0.0.3 starts on a fresh Ledger with matching builds and has no published
Server deployment to carry forward. The five approved old-to-new Server
swaps per transport move to [verification for the first release that supports an upgrade from the previous release](../../../docs/roadmap/v0-0-3.md#next-release-verification).

## Stage 2 — Activate the first committed Event

This stage covers sequential replacement after the previous Server has
drained, successfully retired its reader, and exited. The deployment
checks the drain and `server_reader_retired` records for that process
and confirms its exit before starting the candidate. Stage 1 does not
depend on this change.

Separate read support from activation. Remove eager activation from
reader registration, renewal and retirement. Under the existing SQLite
immediate transaction or PostgreSQL advisory writer lock, check the
selected gated encoding against the current writer and every reader
that might still serve. Insert activation, the first Event, and its
command result together. Rollback leaves none of them. Keep existing
activation records, payloads, and incompatible-reader admission checks.
A read-only check, a replay, or a discarded encoding must not activate
a pair. Concurrent reader admission and first append use the same fence.

An expired lease alone cannot prove that a process drained. An RPC can
pass the entry check before expiry and read afterward. Keep unresolved
incompatible reader registrations blocking first use even after expiry.
Avoid pruning those registrations as proof of retirement. After forced
exit or failed retirement, continue operations using already supported
or existing semantically equivalent encodings. A mandatory new format,
such as Role addition, returns a typed pre-execution blocked result while
the incompatible registration is unresolved. It neither waits under the
writer fence nor reports a successful write. Resolve residual state
through the verified deployment recovery procedure. Automatic expiry-only
takeover and its stronger DB-boundary fencing are outside this stage.

Worker retirement Check/Seal and reoffer readiness need to distinguish
“already active” from “can append with the current reader set.” A
compatibility probe evaluates the latter without activating the Event.
The actual fenced append verifies it again and does the activation.
Keep the existing pause, admission, generation and receipt fences.

Verify both SQLite and PostgreSQL. Pause an old RPC after its entry lease
check, let its lease expire, attempt the first incompatible append, then
resume the old RPC. The append must remain blocked while the old reader
could serve. Cover failed retirement followed by an actual mandatory
new-format write, continued shared-format work, and Worker Check/Seal
and reoffer on a Ledger where the corresponding Event has never been used.
Check both orders of reader admission versus first append and preserve
the existing rollback and uncertain-COMMIT coverage. Reopen with an
approved prior binary after candidate startup and shared writes, then
verify refusal after the first incompatible Event commits. An already
activated pair from an earlier deployment remains a compatibility fence.
