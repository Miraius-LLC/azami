# Design

## Context

The [review at `7a2b86d`](../../../docs/reviews/share-formation-command-entry-review-9.md)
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

1. **Prepare.** Under the writer fence, read registration and the complete
   matching seat set for the requested mode. Check the live observation
   before and during the protected read. Resolve the actor and, for a
   fresh implicit write, infer its Task using the current authorized
   selection rule. Return the scoped proof, pinned selectors and
   negotiated capabilities after finishing the transaction. There is no
   domain mutation.
2. **Admit.** On the issuer, check the durable registration, current
   eligible seats and live observation under the writer fence. Compare
   the entire eligible set when omission or enumeration depends on it.
   Consume the proof once for the exact invocation. Finish entry before
   dispatch in the separate-transaction variant. The joint write variant
   instead admits at the start of the command's write transaction.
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
durable intent match.
and replay codecs for durable replay. A wire intent version does not
change stored intent or Event bytes.

| Situation | Source and behavior |
| --- | --- |
| First dispatch | A CLI-generated Command ID belongs to this fresh invocation. The preparation returns nonsecret resolved Team, actor and target IDs with that ID. The CLI retains these IDs and the exact normalized inputs in its invocation context before execution. It sends the pinned targets explicitly. |
| Lost response, invocation context survives | Reprepare with the retained context and same ID, or use the original explicit inputs. After reauthorization, look up the command range before any new effect. Matching committed intent returns the recorded outcome. Absence proven under the writer fence permits execution of the same fully known intent. Changed intent conflicts. |
| New CLI process, reused ID and omitted target | Use reconciliation-only preparation. Before any inference, look up the authorized committed range, including the legacy lookup path. It can supply the original target if the stored actor, route and other supplied intent fields match. A confirmed matching range returns its existing outcome; it does not rerun target selection. |
| Original intent unavailable | Missing, inaccessible or incomplete evidence cannot identify a previously inferred Task. Return the existing unknown-outcome classification and no write, even after issuer replacement and even when the current open Task is unique. Surface safe guidance to reconcile the original ID or resubmit the originally resolved explicit inputs with that ID. |

A caller-supplied ID with an omitted write target and no retained
preparation context is reconciliation-only. For a fresh write with a
caller-supplied ID, supply the target explicitly. This distinguishes a
possible retry from a genuinely new implicit write without durable
preparations or a new local credential store. Do not treat a lost proof
as a lost or successful commit. Compare committed intent before fresh
input validation, including for historical reports. Require confirmed
COMMIT or authorized verification of the original committed result.

### 3. Decide where to admit writes

Fujii will select a variant before mutation implementation. Both retain
a separate post-lock read on PostgreSQL at `READ COMMITTED`, the existing
transaction-scoped advisory lock shared with other writers and reader
renewal, and SQLite `BEGIN IMMEDIATE`. Both recheck the current Task
and Event gate under the write lock and preserve the final synchronous
Worker check before commit. A Task cancelled after proof arrives keeps
its current intent-specific closed/cancelled behavior. Keep the lock
acquisition and authoritative read as separate statements.

| Write variant | Writer lock acquisitions | Representative SQL cost | Maintainability and failure boundary |
| --- | ---: | --- | --- |
| Separate admission and write | 3: prepare, admit, write | Entry 8. Create body 7–9, total 15–17. Report write body 6–8, total 14–16. | The shared handler boundary and commit decision stay visible. The write repeats authoritative checks to cover changes after admission. More lock traffic, with separately testable phases. |
| Admit within the write transaction | 2: prepare, joint admit/write | Prepare 4. One extra named post-lock admission read within the existing write transaction gives create 8–10 more, total 12–14, and report write 7–9 more, total 11–13. Reusing an equivalent read could reduce that by one. | Fewer lock acquisitions and no unlocked gap before the write. Storage must expose the same narrow admission operation inside the existing outer transaction. Keep the one-use proof decision and write/commit outcome separately observable. No SQL-only policy or nested transaction. |

Check proof expiry at atomic consumption under the admission fence. A
request that waited past expiry before that check fails. Expiry after
consumption does not undo admission or a commit. Current registration,
placement, observation, Task and deadline checks still apply at the
operation decision. If a joint transaction fails after consumption,
fresh proof is required; the same Command ID handles any uncertain
outcome. Before either variant commits, finish every synchronous Rust
veto even if the DB has returned generated values.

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
cannot trigger a singleton fallback that bypasses the check.
The batch proposal in `worktree-wait-batch-eval` should consume this
contract instead of adding independent batch negotiation.

Use the [registered fixture and attribution rules](../../../docs/experiments/storage/postgres-cli-round-trips.md).
One shared counter at the storage execution boundary counts the real
invocation across both RPCs and the body. Attribute each awaited SQL
statement including lock, `BEGIN`, `COMMIT` or rollback once, tagging
entry, decision and body. For the joint variant count the shared
transaction boundaries once. Pool/ping, wire, preparation, TLS, CLI
RPCs and asynchronous work have separate counters. Verify an added
non-history read changes the end-to-end count. Keep both engines'
contracts aligned and use disposable PostgreSQL for exchange budgets.

These are representative warm SQL operation targets, subject to
measurement. Each full entry check budgets begin, lock, one set read,
and finish. Extra checks can be justified and recorded. Bodies are
counted separately; see the write alternatives above.

| Fixture and path | Entry | Additional work | Total |
| --- | ---: | ---: | ---: |
| `task read`, explicit Task | 8 | 1–2 with a coherent authorized lookup | 9–10 |
| `task list`, `member show`, seated `team show` | 8 | 1–2 with a coherent authorized view | 9–10 |
| `team show --operator --team TEAM` | 0 | 1–2 | 1–2 |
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
of the isolated ai-lab environment.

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

Before rollout or rollback, retain the preceding compatible binary
and a restorable deployment configuration and Ledger backup using the
[existing Server procedure](../../../docs/operations/server.md).
During rollback, stop new shared admissions, drain or classify
in-flight writes, and retain their nonsecret Command IDs and resolved
selectors for reconciliation. Restore the preceding Server against
the current compatible Ledger. Use the backup only for actual Ledger
recovery, preserving any commits after the backup. Discard outstanding
proof on the old issuer. Keep both wire paths and the existing reader
activation, codecs, retention and command-range contracts.
