# Design

## Context

The [review at `7a2b86d`](../../../../docs/reviews/2026-12-15-formation-command-entry-design-review.md)
identifies gaps in seat identity and recovery after an uncertain commit.
The count baseline `f7d7ef8` includes batched discovery (`a8d65de`) and
the wait cursor fix (`0679328`), and predates the counted candidate
`1b2b196`. Discovery already uses one history query and can still scan
all Teams under the writer fence. The historical 33 → 23 entry split is
from a different comparison. Recount at the implementation revision.

## Goals / Non-Goals

Share the evidence and authority modes across Formation routes, preserve
actor selection and intent-specific authorization, and reuse named
storage operations on both engines. Keep CLI outputs, stored Events,
delivery state and legacy reading compatible. Batch wait reads remain
a follow-on to shared entry. General projections, reusable tickets,
and driver pipelining are outside this change.


Shared entry covers `task create`, `task write`, `task read`,
`task wait`, `task list`, `member show` and `team show`. Seat
operations such as `member add`, `member move` and `member delete`
keep their existing path. They run less often, and moving their
authorized picker work into preparation would add disproportionate
complexity. A later change must define where the authorized
`ReadPickerView` lookup runs, what it may disclose and under which
authority, and how to preserve Command ID reconciliation before
resolving pane labels and the seating revision.


## Decisions

### 1. Prepare, then admit and dispatch

The CLI uses the existing local provider before preparation and again
after the reply, before submitting proof. An observation failure stops
the CLI before submission. The Server uses its own authoritative
inputs: the configured origin, durable authenticated Worker
registration, and current admitted Worker observation, including
generation and binding revision. The client exchanges matching claims
and the scoped preparation. The Server cannot observe or attest that
a client ran its local provider check.

1. **Prepare.** Read registration and the complete matching seat set for
   the requested mode. Team status uses a read-only snapshot, while
   writes keep the writer fence. Check the live observation before and
   during the protected read. Resolve the actor and, for a
   fresh implicit write, infer its Task using the current authorized
   selection rule. Return the scoped proof, pinned selectors and
   negotiated capabilities after finishing the transaction. There is no
   domain mutation.
2. **Admit.** On the issuer, check the durable registration, current
   eligible seats and live observation. Compare
   the entire eligible set when omission or enumeration depends on it.
   Consume the proof once for the exact invocation. Admit Member writes
   inside the command's write transaction, before applying domain intent.
   Read admission keeps its separate protected step. Team status consumes
   its proof against a read-only snapshot.
3. **Decide.** Verify current authority at the point where the command
   reads or writes. Read authority uses durable registration and
   authoritative seat and Team facts from the same snapshot as the
   authorized view. Verify current in-process Worker observation before
   releasing that view. If retained bodies need a separate read, keep the
   authority and retention check for what that read releases. This
   catches revocation committed by a different Server before the read
   snapshot, without a Team Event or local disconnect. The same boundary
   applies to initialized wait pages.

Member writes require a single actor. Explicit Team selection narrows
the candidate set. Own-context reads may enumerate scoped seats.
A target Member never supplies the actor. An ended coordinator can use
only the existing status scope. Explicit Operator authority uses
existing in-memory authentication and the same dispatch contract.

**Placement identity.** Use the committed placement Event ID for each
`(Team, Member)`, separate from the live Worker generation/revision.
Derive it from authoritative, ordered Ledger replay. An initial seat
uses the Event that places it. An applied add, move or transfer uses
the individual Event that assigns the resulting binding. A withdrawal
removes the identity until another placement commits. Apply these
updates with successful seating batches, including additive Roles.
Legacy binding-free seats remain ineligible. A move away and back
therefore changes the identity even if the Role, pane and session
match; Reports, Tasks, unrelated seating and other unrelated Events
leave this placement identity unchanged. Full and suffix replay must
produce the same identity, including on histories written by old
Servers. No new stored field is needed. Bind the identity for every
eligible context at preparation and compare it at admission, the
read/write decision and reader continuation. Reprepare can supply
fresh evidence for recovery under the existing authorized replay
rules. It cannot revive the earlier proof.

### 2. Normalize intent and reconcile an uncertain write

Use one versioned, typed intent per route. The preparation binds the
route, actor mode, resolved Team, actor and Role, resolved target IDs,
and Command ID when applicable. Canonicalize aliases, omitted defaults
and selector resolution to their typed equivalents. Preserve semantic
list order, exact free text and report body bytes. Sort collections
only where the owning intent defines them as unordered. Preparation sends
a canonical digest for operation fields whose bytes travel only on
execution, such as a Report body. At exchange the Server recomputes it
from the typed request and checks the resolved selectors separately.
Use deterministic encoding with field presence and type boundaries.
Exclude proof, expiry, live observation and trace metadata from the
durable intent match. Keep the existing Ledger intent matching and
replay codecs. A wire intent version does not change stored intent or
Event bytes.

| Situation | Source and behavior |
| --- | --- |
| First dispatch | A CLI-generated Command ID belongs to this fresh invocation. The preparation returns nonsecret resolved Team, actor and target IDs with that ID. The CLI retains these IDs and the exact normalized inputs in its invocation context before execution. It sends the pinned targets explicitly. |
| Lost response, invocation context survives | Reprepare with the retained context and same ID, or use the original explicit inputs. After reauthorization, look up the command range before any new effect. Matching committed intent returns the recorded outcome. Absence proven under the writer fence permits execution of the same fully known intent. Changed intent conflicts. |
| New CLI process, reused ID and omitted target | Use reconciliation-only preparation. Before any inference, look up the authorized committed range, including the legacy lookup path. It can supply the original target if the stored actor, route and other supplied intent fields match. A confirmed matching range returns its existing outcome; it does not rerun target selection. |
| Original intent unavailable | Missing, inaccessible or incomplete evidence cannot identify a previously inferred Task. Return the existing unknown-outcome classification and no write, even after issuer replacement and even when the current open Task is unique. Surface safe guidance to reconcile the original ID or resubmit the originally resolved explicit inputs with that ID. |

A caller-supplied ID with an omitted Task on Report write or an omitted
Team on Task create is reconciliation-only when original inputs were
not retained. Use the Command ID's committed range to identify the
original Team and author before searching its history. For a fresh
command with a caller-supplied ID, explicitly select the omitted
scope. Reconciliation requires the original intent and current
authority. Treat a lost COMMIT acknowledgement as an unknown outcome
until the original commit is verified. Surface this outcome to the CLI
with the same Command ID and original input as the recovery guidance.

### 3. Admit Member writes inside the write transaction

Acquire the writer lock twice on the fresh shared Member write path:
once for preparation and once for the write. The write transaction
owns admission, intent validation, replay, and append. The PostgreSQL
advisory lock stays transaction-scoped at `READ COMMITTED`. Use a
distinct authoritative statement after acquisition. SQLite keeps
`BEGIN IMMEDIATE`. A competing writer's committed seat change,
revocation or Task cancellation is visible before the command decides.

**Storage boundary.** Add the internal operation
`admit_member_write_in_transaction`. It borrows the command's
already-locked `LedgerWriteTx` and receives the expected registration,
seat placements and normalized invocation scope. It checks durable
registration and eligible placements after the lock, including the
whole matching set when omission affects scope. It then calls a bounded
synchronous Server callback to confirm live Worker observation and
atomically validate scope and expiry and consume issuer-local proof.
The callback receives verified facts and performs no database I/O.
The operation returns transaction-scoped authority facts or a typed
rejection. The caller still owns transaction lifecycle, command policy,
replay and append. Transaction and connection handles stay in storage.

After admission the write uses current Task state and the original
Command ID, and enforces intent and Event activation under the same
writer fence. Preserve the final live check and any Rust veto before
commit. A proof that expired while waiting for the lock cannot be
consumed. Expiry after consumption does not undo admission or a commit.
Current authority and command deadlines still apply.

**Separate outcomes.** Record two correlated, typed outcomes per
invocation. The Server records proof as rejected, consumed, or not
reached. Storage records the command outcome as not run, rejected or
rolled back, committed, verified replay, or unknown commit. Correlate
them by request ID without recording proof values, credentials or
payloads. Declare a rollback or commit only when confirmed. If a veto
or rollback follows consumption, the proof stays spent. If COMMIT's
reply is lost, reconcile with fresh proof, the same Command ID and
pinned intent. Keep the existing public errors and recovery guidance.

Create still reserves Worker capacity for the protected destination,
persists the Task, Delivery, reservation and Command range together,
and checks Worker generation and binding again before dispatch.
Worker input admission remains separate. Cancel-first blocks ordinary
input admission; admission-first retains evidence and existing
uncertainty handling. Cancellation notices retain independent
eligibility and deduplication. No retry uses proof to bypass these
decisions.

### 4. Advertise wait capabilities and account for SQL at storage

Land shared entry before the wait batching change. Put the optional
batch capability and its positive maximum visits in the **shared
prepare response** for the pinned report reader. Eight visits may be
an initial Server setting. The client caps each group by the advertised
limit, its own bounds and original wait deadline. Keep singleton
reads if the feature or valid limit is absent. Pin negotiated values
to the issuer and renegotiate on renewal or Server change, preserving
cursors and target/page order. Authentication or binding failure
The CLI pins the placement Event returned for the first report reader.
Before opening a replacement reader, compare fresh preparation with
that placement. An occupant who returns to the same pane and session
under a later placement cannot continue the old cursor.

cannot trigger a singleton fallback that bypasses the check.
[Batched Task wait reads](../2026-12-25-batch-task-wait-reads/proposal.md) use this
contract for batch negotiation. That design records the inspected baseline,
`67cc2684`.

Use the [registered fixture and attribution rules](../../../../docs/experiments/storage/postgres-cli-round-trips.md).
One shared counter at the storage execution boundary counts the real
invocation across both RPCs and the body. Attribute each awaited SQL
statement including lock, `BEGIN`, `COMMIT` or rollback once, tagging
preparation, admission, decision and body. Count the write's
`BEGIN`, lock and finish once for the whole transaction. Pool/ping,
wire, statement preparation, TLS and CLI RPCs have separate counters.
Track asynchronous work separately. Verify an added
non-history read changes the end-to-end count. Keep both engines'
contracts aligned and use disposable PostgreSQL for exchange budgets.

These are representative warm SQL operation targets, subject to
measurement. Preparation or standalone read admission budgets begin,
lock, one set read and finish. For mutations, the entry column covers
preparation. The write column includes one post-lock admission read
and the shared transaction boundaries. The write has four budgeted
operations for begin, lock, admission read and finish. Create adds
four to six for current intent, destination, Event gates and append.
Report writes add three to five for current intent, Event gates and
appending the Event, body and command range. These ranges allow for
generated values and safe separate checks.

| Fixture and path | Entry | Additional work | Total |
| --- | ---: | ---: | ---: |
| `task create`, healthy fenced offer | 4 | 8–10 within the write transaction | 12–14 |
| `task write`, explicit Task | 4 | 7–9 within the write transaction | 11–13 |
| `task read`, explicit Task | 8 | 1–2 with a coherent authorized lookup | 9–10 |
| `task list`, `member show`, seated `team show` | 8 | 1–2 with a coherent authorized view | 9–10 |
| `team show --operator TEAM` | 0 | 1–2 | 1–2 |
| `task wait`, first singleton page | 8 | 4 empty / 5 nonempty | 12 / 13 |
| `task wait`, initialized reader, singleton page | 0 | 4 empty / 5 nonempty | 4 / 5 |

The wait estimate is `BEGIN` + one authority lookup (durable Node and
seat) + one report selection read + an optional batched retained-body
read + `COMMIT`. Use one coherent snapshot for the page and preserve
the live Worker check. The two logic reads may share a query if that
preserves the policy boundary. The referenced wait evaluation's
baseline is 6 SQL operations per empty page and 9 per nonempty page,
excluding setup. Count all visited pages up to the first match or
error. Batch savings, retained-body optimizations, and reader renewal
are separate cohorts.

Report rows/bytes, replay work and writer occupancy for one versus
many Teams. Exercise reader lease renewal under contention. Take
baseline and candidate counts on the same pinned fixture. Start a
shared-entry latency trial only after preregistration and availability
of an isolated test environment.

## Risks / Trade-offs

Issuer-local proof may be lost on restart or routing change. Only
durable Command ID matching establishes a committed outcome. A broad
scan may hide lock occupancy even when statement counts fall. Prefer
shared narrowly scoped storage reads, and accept another query if it
keeps an authority or retention decision auditable on both engines.

## Migration Plan

Deploy Server support first. Verify previous and new CLI, Server and
Worker combinations on both engines. Enable shared entry only on
positive capability negotiation with the actual issuer and supported
Worker evidence. For an explicitly unsupported prepare route,
confirm absence with the compatible legacy handshake before sending
any command. Timeouts, authentication errors, a lost issuer or
uncertain mutation never imply absence. If compatible legacy routes
cannot recover a possibly dispatched implicit target, keep the result
unknown until original inputs are available. Batch wait support and limits
can differ between Servers and must be refreshed on renewal.

Expose Prepare and Execute as additive methods on the existing
`WorkerService`. The preceding Server already routes unknown methods
under this service to the RPC dispatcher, so Prepare can return
Unimplemented without selecting the API's authentication fallback.
After Unimplemented, confirm the missing capability with the existing
authenticated Handshake. An authentication refusal remains an
authentication failure. Current peers negotiate in the Prepare response
and use two RPCs for one command.

Before rollout or rollback, retain the preceding compatible binary
and a restorable deployment configuration and Ledger backup using the
[existing Server procedure](../../../../docs/operations/server.md).
During rollback, stop new shared admissions, drain or classify
in-flight writes, and retain their nonsecret Command IDs and resolved
selectors for reconciliation. Restore the preceding Server against
the current compatible Ledger. Use the backup only for actual Ledger
recovery, preserving any commits after the backup. Discard outstanding
proof on the old issuer. Keep both wire paths and the existing reader
activation, codecs, retention and command-range contracts.
