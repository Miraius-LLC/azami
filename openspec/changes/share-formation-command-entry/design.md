# Design

## Context

The study (`bc81bdd:docs/research/database-round-trip-floor.md`) and
need reviews (`b2606fa:docs/reviews/database-round-trip-floor-need-3.md`
and `8bc0837:docs/reviews/database-round-trip-floor-need-9.md`) use
earlier revisions. The design baseline
`f7d7ef8` includes batched discovery (`a8d65de`) and the wait cursor fix
(`0679328`) but does not include the counted candidate `1b2b196`.
Discovery already has one history query and can still scan all Teams
under the writer fence. The historical 33 → 23 entry split is neither
the current baseline nor a measure of that scan's cost.

The existing [Worker entry](../../../apps/server/src/workers.rs#L771)
brackets discovery with local and server observations and consumes a
preparation after a fresh local observation. [ADR 0011](../../../docs/adr/0011-seated-run-authority.md)
owns actor selection. The [protocol ADR](../../../docs/adr/0003-protocol-transport-and-auth.md),
[Delivery ADR](../../../docs/adr/0004-delivery-and-state.md) and
[storage ADR](../../../docs/adr/0005-storage-and-speed.md) continue to
govern their boundaries.

## Goals / Non-Goals

- Put common evidence, capability negotiation, and actor resolution in
  one entry path. A new command declares its authority mode, intent and
  selector rules, then uses the same admission. Its handler owns the
  command's policy and retry behavior.
- Reuse named storage reads and the existing transaction and replay
  helpers on SQLite and PostgreSQL. Permit a safe reread or tail fallback.
- Preserve CLI forms, output, visibility, errors and stored contracts.
  Keep general projections, cross-invocation tickets, single-request
  proof, wait batching, and driver pipelining outside this change.

## Decisions

### 1. Prepare, then admit and dispatch

The CLI observes the local pane/session before preparing. It sends
protocol capability support, requested intent and selectors, and a
Command ID for mutations, with the configured Worker's credential.
The Server derives the Node from the authenticated registration. Local
observation comes from the existing host provider. The Server compares
it to the current admitted Worker generation and binding revision.

1. **Prepare.** Use a protected view of Worker registration and the
   complete matching seat set for the selector mode. Confirm the live
   observation before and while the protected view is valid, and return
   a scoped opaque preparation plus negotiated capabilities. Prepare
   performs no domain mutation. Finish the DB transaction before
   replying. The CLI observes again after the reply, which brackets
   discovery and puts a fresh check between preparation and exchange.
2. **Admit and dispatch.** On the issuing Server, read current
   registration and eligible seat facts again under the writer fence.
   Compare the whole eligible set for a scope that depends on omission
   or enumerates contexts, including a newly added second match. Check
   live generation and revision and atomically consume the preparation
   against the exact intended invocation. Finish the entry transaction
   before dispatch. Pass the verified context directly to the existing
   handler in the proof-bearing request. No independent negotiation
   or general-purpose reusable Member credential is needed for this
   command. For wait, reuse current reader issuance and lifetime rules
   at initial admission, scoped to report reads and the pinned seat.

The modes are single-seat Member, scoped own-context inspection,
initialized report reader and explicit Operator where supported.
Selecting a target Member never selects the actor. Explicit Team
selection narrows the candidate set. Operators use the existing
in-memory authentication and enter the same dispatch contract without a
Member preparation. An ended coordinator can use only the existing
authorized status view. Wait retains current per-page provider checks,
reader reauthorization, target/page order, early match and error
precedence. Renewal requires proof for the same seat and keeps the
existing cursors. The Server refuses commands or scopes it did not
negotiate. It maps refusals through the owning typed errors without
echoing credentials or submitted values.

### 2. Keep the authority and commit decisions visible

| Guard | Design and verification boundary |
| --- | --- |
| Seat and credential recheck | Admission pins actor, scope and observation. It does not grant later execution on its own. Authorize read results against current state at the applicable read point. Under the command writer fence revalidate binding, current Worker registration, role, lifecycle and current generation/revision before effect. Preserve the final synchronous live check where present, including changes to observation or lease without a Team Event. Never replace a failed Member with another seat or Operator. |
| Read after acquiring the lock | Retain the PostgreSQL `READ COMMITTED` writer transaction and the same transaction-scoped advisory lock shared with other writers and reader renewal. Use a distinct statement after acquiring the lock so it sees the preceding commit. SQLite keeps `BEGIN IMMEDIATE` before the equivalent protected read. Keep the current Event gate in the write transaction. |
| Durable result and an unknown COMMIT | A preparation is single-use independently of durable Command ID replay. Pin the resolved actor, target and canonical intent before the write can be sent. For omitted Task selectors, resolve the authorized target as part of preparation with the existing selection rule; the writer checks the resolved command and target again. On uncertain outcome, obtain fresh proof for the original context and use the same Command ID and intent. Look up the recorded range and compare authorization and intent before considering a fresh append. Never infer a different open Task or allocate a new ID for an ambiguous retry. If the original target is unavailable and cannot be recovered from the authorized recorded command, report the unknown outcome and guide the caller to inspect the original Command ID or resubmit the original explicit inputs. A changed intent conflicts. Preserve legacy replay order, including matching historical reports before new-body validation. Return success only after confirmed commit or authorized reconciliation of an existing committed result. Finish after any Rust veto, including validation of returned values. |
| Delivery and cancellation order | Create resolves the destination and reserves runtime Worker capacity under the existing writer fence. Commit Task, Delivery, reservation and command range together, then recheck generation/revision before dispatch. Worker input admission remains separate. Cancel-first blocks ordinary admission; admission-first retains the recorded evidence and existing resolution rules. Cancellation notices have independent eligibility and deduplication. Seat moves, notice withdrawal, deferral and uncertain input retain their current fences. Lost responses cannot authorize a second submission. |
| Older versions and retained reports | Keep Event, schema and wire versions independent, existing reader activation gates, legacy command-range lookup and Event codecs. Keep the stored bytes, Report body retention and errors, including omission of expired content. The new path and the legacy path use the same body handlers and policies. |

The adapter may return Worker registration, matching seat inputs and
history positions as a set, with shared replay in Rust. Prefer bounded
indexed inputs where available and keep the safe existing tail and
replay paths. Separate Worker and seat queries if that keeps the
storage contract readable or avoids loading unrelated facts under the
lock. Use the same operation names and backend contract tests on both
engines. A giant CTE or handwritten equivalent per command would make
authority review and backend parity harder. Do not use a fixed budget
as a reason to remove a protected read or a commit acknowledgement.

### 3. Count shared entry and command bodies separately

Use the [PostgreSQL round-trip experiment's fixture and attribution rules](../../../docs/experiments/storage/postgres-cli-round-trips.md).
Count each awaited `BEGIN`, SQL statement (including advisory lock),
and `COMMIT` once on the synchronous command path. Record rollbacks for
failure cohorts separately. Attribute pool checkout/pings, prepare,
TLS and protocol traffic, CLI RPCs, and background reader/Worker work
separately. Use the real command and Server with disposable PostgreSQL.
Refresh the baseline at the integration revision before comparing a
candidate. Preserve outputs and committed effects against the same
fixture.

These are planning budgets in **awaited SQL operations**, for warm first
attempts. A fresh Member entry targets two protected checks with
`BEGIN`, lock, one set read and `COMMIT` each. Its eight-operation
goal assumes the necessary seat and registration facts can be obtained
with one clear shared read per step. If extra readable operations are
needed, record their reason. Keep the body counts distinct.

| Fixture command and path | Shared entry | Body | Total |
| --- | ---: | ---: | ---: |
| `task create`, explicit Team and recipient, healthy fenced offer | 8 | 7–9 | 15–17 |
| `task write`, explicit Task | 8 | 6–8 | 14–16 |
| `task read`, explicit Task, nonempty page | 8 | 1–2 | 9–10 |
| `task list`, authorized first page | 8 | 1–2 | 9–10 |
| `member show`, one matching context | 8 | 1–2 | 9–10 |
| `team show`, seated | 8 | 1–2 | 9–10 |
| `team show --operator --team TEAM` | 0 | 1–2 | 1–2 |
| `task wait`, first page for one Task | 8 | 1–2 | 9–10 |
| `task wait`, page on the initialized reader | 1 | 1–2 | 2–3 |

The two listed wait budgets are for one page; an existing multi-Task
sweep repeats the per-page work. The earlier research's one-read
batched wait sweep is a separate candidate. Explicit Task fixtures do
not count the optional lookup to infer and pin a Task. Include inferred
targets, multiple contexts, one versus ten Teams, and eligible-set
changes as additional cohorts. Count deferrals, receipts, conflicts,
renewal, replay, and compatibility fallback separately. Report any
remaining multi-Team scan in rows/bytes, replay work and lock occupancy,
and check reader lease renewal under contention. A fixed query count
does not guarantee bounded work. Derive regression budgets from the
verified candidate paths and record deliberate changes with reasons.
Run latency comparisons only after the isolated ai-lab environment is
available and a shared-entry comparison is preregistered. The existing
remote experiment's first A/B factor is Event activation batching.

## Risks / Trade-offs

- Two protected checks still pay for locking. A broad scan could increase
  writer occupancy despite fewer exchanges. Measure occupancy separately
  and prefer reusing the smallest authoritative view or the existing
  bounded replay path.
- Issuer-local preparations can be lost on restart or routing changes.
  Retry through fresh preparation for the pinned context; after possible
  dispatch use durable Command ID reconciliation.
- Combining discovery with admission can incidentally widen scope or
  hide newly ambiguous selection. Test old and new entry against
  identical inputs, including gained/lost matches and mid-command
  revocation.

## Migration Plan

1. Introduce the shared entry and named storage operations alongside
   legacy routes. Negotiate the version in the preparation response from
   the issuing Server. A first-contact unsupported probe can use the
   legacy handshake to confirm capability absence before any command
   is sent. Count this compatibility probe outside the warm new path.
   Deploy Server support first and use shared entry only when confirmed.
2. During rolling replacement keep legacy clients, Worker connection
   capabilities and the previous compatible Server operational.
   Unsupported entry selects the existing Member flow only before
   command dispatch, with the same actor mode. A rejection, unconfirmed
   response, expired challenge or wrong issuer is not a signal to
   downgrade authority or retry a mutation on a different route.
3. Roll back the new entry without schema or Event migration. Drop
   outstanding preparations with the issuing process. Reconcile
   uncertain writes through existing compatible Command ID handling,
   with pinned inputs and fresh authority. Preserve the legacy wire path
   during the compatibility window.
