# Database round-trip floors for seated commands

## Scope and units

The code survey uses `origin/develop` at `210fbc7`. This is a static
analysis for a warm connection, an active Team, and a successful first
attempt. The default seated paths resolve the caller's seat. For the
comparison, the target Task is explicit where applicable. Retries, reader
lease renewal, pool checkout checks, statement preparation, and connection
and TLS setup are outside the floor. Rediscovering a lost seat or connection
can add exchanges.

The first target is shared entry: **eight** warm DB exchanges for a fresh
seated invocation, compared with **23** in the prior one-Team candidate.
That target keeps separate protected checks before and after fresh local
observation. Budget the command body separately.

A **statement exchange** in the earlier count is one awaited SQL operation,
including explicit `BEGIN` and `COMMIT`. A **DB round trip** below is a
server-to-PostgreSQL send/receive phase that the next decision depends on.
One phase can carry several ordered statements. A **CLI request** is a
separate CLI-to-server exchange, which can cause several DB exchanges.
SQLite has zero database network round trips because it is embedded. Its
comparable costs are statements, storage work, and transaction boundaries.

## Observed code paths and prior counts

- **Resolve and authenticate.** The CLI observes the pane and session,
  discovers the seat, then obtains a Member credential. Discovery reads
  Worker registration and scans Team histories under the ledger writer
  lock. Credential preparation and exchange each check the current seat
  and enter a write transaction to recheck the Worker and read the current
  sequence. Between them the Worker verifies the local binding again, and
  the server consumes the matching preparation once. The main Member RPC
  negotiates and authenticates again, and authorization for the operation
  reads its own current state. [CLI selection, main.rs:231](../../apps/azami/src/main.rs#L231),
  [Member inspection, main.rs:861](../../apps/azami/src/main.rs#L861),
  [discovery and exchange, workers.rs:771](../../apps/server/src/workers.rs#L771),
  [storage, ledger.rs:941](../../packages/storage/src/ledger.rs#L941),
  [credential snapshot, ledger.rs:1014](../../packages/storage/src/ledger.rs#L1014),
  [local proof, member_credentials.rs:24](../../apps/worker/src/member_credentials.rs#L24),
  [one-use preparation, member_tokens.rs:66](../../apps/server/src/worker_access/member_tokens.rs#L66),
  [Member authentication, workers.rs:375](../../apps/server/src/workers.rs#L375).
- **Write and deliver.** PostgreSQL writers use `READ COMMITTED` with a
  transaction-scoped advisory lock and SQLite writers use `BEGIN IMMEDIATE`.
  Under that protection the write path reads prior command results and
  current state, checks the actor and admissible transitions, and checks
  Event activation. The append, report body when applicable, and command
  range share a transaction. Create reserves Worker capacity against the
  resolved destination while writing and dispatches after commit, rechecking
  the generation and observed binding revision. Worker input requires a
  separate admission before submission. Cancel and admission are ordered by
  the serialized ledger transitions. An ambiguous prior submission cannot
  be retried as if nothing happened. [Transactions, ledger.rs:66](../../packages/storage/src/ledger.rs#L66),
  [writer lock, ledger.rs:120](../../packages/storage/src/ledger.rs#L120),
  [commit path, ledger.rs:2298](../../packages/storage/src/ledger.rs#L2298),
  [delivery reservation, ledger.rs:2535](../../packages/storage/src/ledger.rs#L2535),
  [Event/body/range writes, ledger.rs:2656](../../packages/storage/src/ledger.rs#L2656),
  [dispatch, run_commands.rs:472](../../apps/server/src/run_commands.rs#L472),
  [post-commit check, registry.rs:489](../../apps/server/src/workers/registry.rs#L489),
  [Worker submission, delivery.rs:450](../../apps/worker/src/delivery.rs#L450),
  [admission and cancellation, run.rs:791](../../domain/formation/src/run.rs#L791),
  [recovery, recovery.rs:60](../../domain/formation/src/run/recovery.rs#L60).
- **Read and wait.** Reads replay the committed Team history and authorize
  the requested view. A Task report page loads bodies in a separate
  transaction if there are entries, with the existing retention rules.
  The wait loop reuses a negotiated report reader and checks the local seat
  binding on each page. Its state tracks paging and consumed cursors
  separately and visits targets in order. A Result can still match with an
  older sequence than the consumed cursor, which gates Progress.
  [Read projection, run_reads.rs:398](../../packages/application/src/run_reads.rs#L398),
  [report page, run_reads.rs:349](../../packages/application/src/run_reads.rs#L349),
  [body lookup, report_content.rs:124](../../packages/storage/src/ledger/report_content.rs#L124),
  [wait loop, main.rs:2341](../../apps/azami/src/main.rs#L2341),
  [wait cursors and selection, task_wait.rs:56](../../apps/cli/src/task_wait.rs#L56).
- **Version guard.** The active Event kind/version set depends on compatible
  reader leases, and writes require activation in the transaction that
  appends the Events. Schema, Event and wire versions are separate.
  [Activation and gate, event_registry.rs:546](../../packages/storage/src/ledger/event_registry.rs#L546),
  [PostgreSQL gate, ledger.rs:163](../../packages/storage/src/ledger.rs#L163),
  [ADR 0005](../adr/0005-storage-and-speed.md#migrations-and-version-compatibility).

The counts below are statement exchanges from the earlier one-Team
PostgreSQL fixture, available as
`1b2b196:docs/experiments/storage/postgres-cli-exchange-budget.md`.
Its methodology and source breakdown are in
`1b2b196:docs/research/database-round-trips.md`. This checkout predates that
candidate. The two columns refer to the prior experiment's baseline and
candidate, which did not record wait. They bound the work still worth
investigating rather than predicting network latency.

| Command | Prior statement exchanges, baseline → candidate |
| --- | ---: |
| `task create` (healthy fenced offer) | 51 → 35 |
| `task write` | 46 → 34 |
| `task read` | 39 → 27 |
| `task list` | 36 → 24 |
| `member show` (self) | 36 → 24 |
| `team show` (seated) | 36 → 24 |
| `team show --operator --team TEAM` | 3 → 1 |

For wait, static counting on the same path gives the following. Discovery
costs `7 + N` statements for `N` Team histories. Preparing and exchanging
credentials costs `19 → 13`, and negotiating the report reader costs
`3 → 1`. The first reader setup therefore costs `29 + N → 21 + N`.
Once initialized, a loop iteration reads one page and costs `6 → 2`
statements for an empty page or `9 → 5` for a nonempty page. A sweep over
all requested Tasks with no early match costs `6P + 3B → 2P + 3B` for
`P` pages, `B` of them nonempty. Longer histories can require further
pages. Inferred Task paths may add work outside the explicit-target
comparison. [Reader setup, client/lib.rs:1806](../../packages/client/src/lib.rs#L1806),
[page RPC, formation_reads.rs:368](../../apps/server/src/formation_reads.rs#L368).

## Shared command entry

The largest repeated cost today is establishing who may run the command.
Count entry through authentication in the main RPC. The body starts
with intent-specific authorization and includes retry rules, reads and
writes. Authentication inside the command RPC adds DB work without
adding a CLI request.

### Current entry costs

Let `N` be the number of distinct Team histories searched, including
ended Teams. These are warm awaited PostgreSQL statement exchanges.
The candidate figures derive from the individual changes in `1b2b196`,
which left discovery unchanged.

| Shared stage | Baseline → candidate | Why it reads or locks |
| --- | ---: | --- |
| Discover the acting seat, if needed | `7 + N → 7 + N` | Read Worker registration at handshake and RPC entry. Then begin, lock, recheck registration, find distinct Teams, fetch one history per Team, and commit. Preserve the complete matching seat set for the observed Node/pane/session, with local observation before and after. |
| Prepare and exchange a Member credential | `19 → 13` | One Worker registration read at negotiation. Each step reads registration and Team history for the occupant and role, then locks and rechecks the Worker and current Event position. If the Team advanced, it reads the tail or replays again. A fresh local observation occurs between the steps. Exchange checks generation and binding revision and consumes the proof once. The candidate removed transaction boundaries around single reads and combined registration with sequence lookup. |
| Negotiate the Formation request | `3 → 1` | Verify the token against the current occupant and observation while negotiating capabilities. |
| Authenticate the Formation RPC | `3 → 1` | Verify the token, occupant, role, binding and live observation at the actual request. Ended-coordinator access is intent-specific. |
| **Seated total with discovery** | **`32 + N → 22 + N`** | **33 → 23** in the one-Team fixture, before command-specific authorization and DB work. |

Sources: [seat selection, main.rs:231](../../apps/azami/src/main.rs#L231),
[Worker negotiation, workers.rs:500](../../apps/server/src/workers.rs#L500),
[discovery, ledger.rs:941](../../packages/storage/src/ledger.rs#L941),
[preparation/exchange, workers.rs:819](../../apps/server/src/workers.rs#L819),
[locked Worker and Event-position checks, ledger.rs:1014](../../packages/storage/src/ledger.rs#L1014),
[Member authentication, workers.rs:375](../../apps/server/src/workers.rs#L375).
This is six CLI requests before the command RPC: two for discovery, three
for Member credentials, and one for Formation negotiation.

| Command or path | Entry exchanges, baseline → candidate | Body exchanges, baseline → candidate |
| --- | ---: | ---: |
| `task create`, seated, healthy fenced offer | `32 + N → 22 + N` | `18 → 12` |
| `task write`, seated, explicit Task | `32 + N → 22 + N` | `13 → 11` |
| `task read`, seated, explicit Task, nonempty page | `32 + N → 22 + N` | `6 → 4` |
| `task list` | `32 + N → 22 + N` | `3 → 1` |
| `member show` or seated `team show`, one context | `32 + N → 22 + N` | `3 → 1` |
| `team show --operator --team TEAM` | `0 → 0` | `3 → 1` |
| `task wait`, first page with discovery | `32 + N → 22 + N` | `3 → 1` empty, `6 → 4` nonempty |
| `task wait`, subsequent page on the same negotiated reader | `3 → 1` | `3 → 1` empty, `6 → 4` nonempty |

With both actor selectors supplied, task commands skip discovery, so
entry is `25 → 15`. With just the Team supplied, the CLI still finds the
Member. Omitting the Task on read/write adds a status RPC to infer it,
costing `28 → 16` extra exchanges, including repeated credential
issuance and authentication. Member inspection can enumerate seats.
After one discovery, each context costs `25 → 15` for entry and
`3 → 1` for the status body. Self-inspection with no seat can return
after discovery. The Operator path authenticates against in-memory
credential digests and requires zero DB setup.
[Task inference, main.rs:357](../../apps/azami/src/main.rs#L357),
[Member inspection, main.rs:861](../../apps/azami/src/main.rs#L861),
[status client, client/lib.rs:1739](../../packages/client/src/lib.rs#L1739),
[Operator negotiation, workers.rs:500](../../apps/server/src/workers.rs#L500).

### Fixed entry path to evaluate

Use one logical entry sequence for every command: resolve the principal
and scope, verify fresh evidence, then enter the command. For a fresh
seated invocation, the existing challenge and live proof give two steps.

1. Load Worker authority and the candidate seat set together, optionally
   filtered by explicit selectors. Check live observation and return a
   short-lived scoped challenge and the negotiated capabilities. Include
   all matching contexts when seat inspection enumerates them.
2. Receive proof after fresh local observation. In a new protected check,
   revalidate registration, seats, role, Team lifecycle, generation
   and binding revision. Consume the challenge once and admit the command
   in the same request. Close the first DB transaction before the CLI
   observes its pane. A body read authorizes at its own coherent read
   point, and a write revalidates current binding, intent and Event
   admission under its writer lock.

This gives two CLI requests in total for fresh entry and execution. The
**lower bound is two authoritative DB observations** while keeping the
two-sided proof. The first establishes what the challenge binds. The
second checks that it still holds after the local observation. If both
steps keep today's lock and synchronous Rust decisions, the DB floor is
**four dependent warm round trips** with ordered batching: send
begin/lock/read, then finish after Rust validates, twice. Both steps
still need a fresh post-lock snapshot and confirmed transaction
completion. Fewer DB phases would require proving equivalent checks at
those boundaries.

A practical first budget is **eight awaited DB exchanges** for fresh
seated entry, independent of the command and Team count: begin, lock,
one set query, finish, twice. This assumes a set lookup can return
registration, seats and necessary history positions in one query per
step. Validate result size and replay cost as well as the count.
Explicit selectors narrow the same lookup. Operator authentication stays
at **zero** DB entry exchanges. An initialized wait reader can reuse
setup and aim for **one** current authentication lookup per sweep.
These paths follow the same logical sequence with different credential
evidence, without paying for a new challenge on every poll or Operator
request.

### Planning budgets after common entry

These warm, sequential SQL targets allow for generated sequences and
replay checks. They are deductions. This study recorded no measurements.

| Body after entry | Additional awaited DB exchanges to aim for | Fresh seated total with eight for entry |
| --- | ---: | ---: |
| `task create` | **7–9**. Begin/lock, grouped command replay/destination/Event checks, reserve in Rust, grouped Event inserts and command range with returned sequences, commit. Allow another protected read or write group for a dependency. Post-commit deferral, admission and receipts are separate. | **15–17** |
| `task write` | **6–8**. Begin/lock, grouped replay/binding/Task/Event checks, grouped Event/body/range writes with generated sequence dependencies, commit. | **14–16** |
| `task read` | **1–2**. Authorized report page, plus a set lookup if retained bodies are fetched separately. | **9–10** |
| `task list`, `member show`, `team show` | **1–2**. Authorized current view. Batch inspection contexts with the existing visibility rules. The Operator path already reaches **1** body exchange in the prior candidate. | **9–10** |
| `task wait`, one batched sweep | **1–2**. Read per-target pages and cursor state together, with at most one separate body lookup. An initialized reader targets **2–3** per sweep including one fresh entry lookup. | **9–10** for the first sweep |

For inferred Tasks, aim to choose the held Task in the authorized body
read or locked write decision, allowing **one** extra scoped lookup if
it must be separate. Retain no-match/ambiguity behavior, the selected
target on retry, and Command ID checks. For multi-context reads and
wait, batching must preserve visibility and report/error selection.
Track entry and body budgets separately, including omitted selectors,
Operator requests, multi-seat inspection, empty and nonempty polls,
and revoked or moved seats. Measure and reduce shared entry before
pursuing the absolute body floor. Changes to challenge scope, the trust
boundary, or mixed-version negotiation need an ADR.

## Deduced lower bounds

These floors count DB round trips, including any authoritative lookup or
validation of the actor needed for the operation. They assume the request
reaches the server with sufficient trusted information to identify the
current caller, or that the DB can resolve an omitted selector within the
same access. The current discovery and proof protocol has its own causal
phases. Reaching a command floor can require changing that protocol while
preserving its guarantees.

| Command | Warm DB round-trip floor | What forces the exchange |
| --- | ---: | --- |
| `task create` | **2** with the current live reservation dependency | Obtain the advisory lock and current state, including command replay, authority, destination and Event gates. Rust must know the protected destination before reserving Worker capacity. Once the outcome is known, submit the corresponding atomic changes and wait for commit before any dispatch. |
| `task write` | **2** with Rust deciding after the lock. **1** if the DB can make the complete decision under the lock. | The authorized actor, Task transition, command identity, and Event gate must be checked in serialization order. The Report Event, body and command record must commit together. A single DB-side execution could lock, check, append and confirm commit. |
| `task read` | **1** | Resolve the current seat, authorize the read, and fetch current report metadata and still-retained bodies at one coherent read point. **2** if Rust first authorizes from replay and must then request allowed bodies. |
| `task list` | **1** | Read the authorized Member's current inbox, including observable cancellation and recovery information, at a coherent read point. A cached seat alone cannot establish the latest cancellation state. |
| `member show` | **1** | Resolve the current binding and return the authorized status view, including its current restricted Member and Task information. Self inspection can enumerate several matching seats, while command actor selection must still reject ambiguity. |
| `team show` | **1** | Read the current Team and caller's permitted view. This includes the Operator path, which already reached one statement in the prior candidate. A read model should not widen Member visibility. |
| `task wait` (one logical sweep) | **1** per poll, with a batched authorized read | A poll must establish whether a matching report exists at the current read point. Fetch per-Task cursors, ordered pages and retained bodies together. Preserve the existing task/page order, early result, error behavior and cursor semantics in any batching. |

For writes, the first phase can carry ordered statements for `BEGIN`,
lock acquisition, and validation reads. The second can carry conditional
writes and `COMMIT` once Rust knows all the choices and SQL failures abort
the transaction. If Rust must inspect a write result before deciding
whether to commit, that adds a causal phase. Plain sequential SQL with
separate awaits for begin, lock, grouped reads, grouped writes, and commit
uses about five exchanges before any additional dependency. Keeping the
advisory lock and durable commit does not by itself require separate
network waits for each statement.

**One DB round trip is the absolute lower bound for a new durable write.**
It could include ordered commands inside the database, with post-lock
checks and no application callback between them. For create, one round trip
is conditional on eliminating the cross-boundary dependency without
weakening it. In particular, pre-reserving a permit from an earlier read
would have to prove equivalent behavior for destination changes,
generation, capacity and retries inside the protected decision. The
current design yields two causal phases on the healthy path. If the
post-commit binding check discovers a change and records a deferral, that
is a later write. Worker admission and receipts are also causally separate
from create. Durability means a successful commit acknowledgement under
the existing DB settings. If the connection drops before that
acknowledgement, preserve recovery with the same Command ID and avoid
resubmitting ambiguous input. [PostgreSQL protocol flow and transaction
completion](https://www.postgresql.org/docs/current/protocol-flow.html),
[WAL commit settings](https://www.postgresql.org/docs/current/runtime-config-wal.html).

The read floor assumes that DB-backed state can change through another
server. A local cache can reach zero only if it can prove coverage of all
changes relevant at the read point, including revocation and expired
content. An event-driven wait can have zero idle polls after an authorized
initial read, with authoritative catch-up on wake, reconnect, or gaps.
That changes how waiting operates. PostgreSQL `LISTEN` requires committing
the subscription before reading the initial state to avoid a startup gap.
A notification is a wake-up signal and the durable cursor remains the
source for catch-up. SQLite would need its own cross-process wake-up or
polling path. [PostgreSQL LISTEN](https://www.postgresql.org/docs/current/sql-listen.html).

## Ways to approach the floors

Savings below overlap. A removed request or SQL statement need not
translate to a full network round trip. The maintainability estimates
consider where a rule change lands, which tests establish equivalence,
and what a new command or Event must implement.

| Approach | Expected reduction | Maintainability | Safety, migration and SQLite |
| --- | --- | --- | --- |
| Shared two-step entry | **23 → 8** awaited exchanges is the one-Team planning target, with a four-round-trip batched floor under the stated assumptions. | Centralizes proof and seat rules in the entry path. New commands declare the actor and selection policy, then implement their own intent. Test the entry contract once across both backends, with route-level tests for scope and proof bypass. | Keep both protected checks and the locked write recheck. Same entry contract on SQLite. Mixed-version support adds transition work. |
| One authenticated command request | Removes separate CLI setup requests. The earlier candidate spends up to `20 + N` statements on discovery and credentials before replacement checks. | Can simplify every handler if protocol, client and server share one admission contract. More expensive if new routes supply their own proof handling. Test mixed versions, errors, seat ambiguity and moved or revoked seats through the wire. | Must replace the fresh observation between challenge and exchange with equivalent trusted evidence and replay protection. Both backends share the protocol. |
| Short-lived verified seat or credential | Can avoid repeated setup on hits, overlapping the same `20 + N` potential saving. Keep the final authoritative check. | Adds token lifecycle to client and server and invalidation to every relevant seat, role and Node change. New transitions must preserve the same fences. Multi-server tests need expiry, revocation, gaps and reconnects. Prefer request-local reuse while that is sufficient. | TTL bounds exposure. Current authorization still needs revocation and generation checks. A local cache cannot cover other processes on either backend. |
| Transactional current-state read projection | Can reduce authorized reads or a batched wait sweep to one statement and avoid repeatedly transferring and replaying history. | Higher initial cost in schema, writer and rebuild code. A single projection updater and shared queries let new read commands compose existing facts. New Events affecting those facts update one projector. Use the same replay-equivalence, mixed-writer and rollback fixtures on both engines. | Keep projections additive and rebuildable, update them with append and applicable report references, and fall back to replay safely during rollout. Indexes add write work. |
| Replay snapshot with tail | Bounds Event transfer and replay. May leave statement counts unchanged. | Mostly affects snapshot creation, loading and versioning inside replay. New commands use the existing replay entry point. New Event versions need snapshot-plus-tail versus full-replay fixtures and an incompatible snapshot fallback. | Retain the Event log as source of truth and preserve both backends' recovery and retention rules. |
| Small shared set queries and batches | Combining five create activation checks previously removed four statement exchanges. Grouping `k` independent operations can remove up to `k - 1`. | One storage helper per stable operation, such as checking a set of Event gates. New callers reuse it. Contract tests for ordering, errors and rollback, plus count budgets, protect the helper. | Prefer SQL both engines support. Keep post-lock visibility and the scope of each authorization check. |
| Large CTE or handwritten SQL per command | Can collapse several dependent operations into fewer statements. The gain depends on each query and its backend implementation. | Low when one query encodes several domain rules or every command owns a variant. A policy change then touches multiple SQL paths and Rust behavior, and may require one implementation per engine. Differential and rollback tests help detect drift, but new commands still need to replicate the rules. | PostgreSQL DML CTEs share a snapshot. SQLite cannot feed DML `RETURNING` into a CTE. Preserve explicit boundaries where the lock or returned values affect the next decision. |
| PostgreSQL pipelining | With one application decision, about five sequential statement groups could approach two dependent wire phases. | Can stay in one adapter path if it runs existing, named operations. Otherwise it introduces pipeline and sequential implementations. New commands should use those same operations. Test abort, unknown commit, connection reset and pooled reuse on PostgreSQL. | Confirm driver support and successful commit. SQLite has no network saving and retains equivalent transaction semantics. |
| DB-side procedures | A complete DB-side decision can reach one round trip on the write path. | Moves policy from Rust into PostgreSQL and leaves a second implementation for SQLite. New domain rules affect both, with shared behavioral fixtures and migration tests needed for every supported version. Keep domain decisions in Rust unless evidence justifies that ongoing cost. | Preserve lock order, post-lock reads, retries, version gates and commit acknowledgement on both engines. |
| Connection reuse | Avoids cold connection, TLS or prepare phases. SQL statement counts stay the same. | Usually localized to pool policy in the adapter. Commands need no changes. Use connection lifecycle checks and the remote experiment to distinguish reconnects from normal request cost. | Evaluate only the affected lifecycle and backend. Keep existing current-state checks. |
| Event-driven wait | Can remove repeated empty polls while retaining initial reads and catch-up. | Adds subscription and reconnect paths across server, client and adapters. Reuse the authorized cursor reader so new report kinds do not add another delivery path. Test subscription gaps, duplicates, disconnect and polling fallback. | Use notifications or CDC as wake-ups. Keep durable cursor catch-up and a SQLite-compatible fallback. |

Treat the budgets as regression checks on representative paths, rather
than requirements to keep a fixed SQL string or exact query shape.
Keep separate statements when they make a safety decision visible.
For example, retain a post-lock read separate from lock acquisition,
leave the Worker reservation in Rust between reading the destination
and recording the result, and accept a second query for retained bodies
if merging it duplicates scope or expiry rules across commands or
engines. Two clear shared operations are preferable to a command-specific
query that saves one exchange at the cost of duplicated policy. If an
intentional extra exchange preserves those boundaries, update the
affected count budget with the reason and keep tests for the behavior
and the remaining budget.

A PostgreSQL statement at `READ COMMITTED` has a snapshot taken at
statement start. If a single CTE waits for the advisory lock and then
reads validation state from that snapshot, it can miss the write that
just released the lock. Use a distinct post-lock statement, even if
both statements travel in the same wire phase. A DB-side implementation
must also arrange a fresh post-lock snapshot, for example with distinct
queries under the documented `VOLATILE` function rules. DML CTE
substatements share a snapshot and their execution order cannot be used
to infer visibility of sibling writes. Pass values with `RETURNING`
where supported and keep the actual commit as the success boundary.
Pipeline mode runs commands in order, skips queued commands after an
error through the synchronization point, and still requires reading the
commit result. This is a PostgreSQL protocol capability. It does not
establish that Azami's current SQLx paths pipeline it.
[PostgreSQL advisory locks](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS),
[Read Committed](https://www.postgresql.org/docs/current/transaction-iso.html#XACT-READ-COMMITTED),
[function snapshots](https://www.postgresql.org/docs/current/xfunc-volatility.html),
[CTE writes](https://www.postgresql.org/docs/current/queries-with.html#QUERIES-WITH-MODIFYING),
[pipeline mode](https://www.postgresql.org/docs/current/libpq-pipeline-mode.html),
[SQLite RETURNING](https://www.sqlite.org/lang_returning.html#limitations_and_caveats),
[SQLite isolation](https://www.sqlite.org/isolation.html).

### Read projections and snapshots

A query projection indexes current facts for a read shape, such as
current Member binding or ordered report metadata. An aggregate snapshot
stores replayed state at a covered sequence and restores it together with
the Event tail. It can reduce both read and write replay with no reduction
in statement count if the same exchange already fetched the history.
Asynchronous materialized views are common in event sourcing. Their lag
can suit advisory displays, while fresh authorization and delivery
ordering require confirmed coverage of the relevant committed state.
[Azure Event Sourcing pattern](https://learn.microsoft.com/en-us/azure/architecture/patterns/event-sourcing),
[Akka snapshot recovery](https://doc.akka.io/libraries/akka-core/current/typed/persistence-snapshot.html).

ADR 0004 already calls for updating current-state projections in the
append transaction. For a projection trusted by these commands, a
rebuild needs a consistent starting point, deterministic tail replay,
and an atomic handoff to current state under the existing writer
serialization or an equivalent freshness proof. Track the covered Event
position and projection version. Global sequence numbers can have gaps
and interleaved Teams. Compare to full replay and keep a replay path for
incomplete or incompatible derived state. Keep retention enforced against
the current report body store, including after rebuild. A projection that
copies body text could otherwise surface purged content.
[ADR 0004](../adr/0004-delivery-and-state.md#phase-1-ledger-data),
[body retention, report_content.rs:124](../../packages/storage/src/ledger/report_content.rs#L124).

An old writer can append a supported Event without maintaining the new
projection. Even a complete backfill can become stale immediately after
that write. During the compatibility window, use replay when completeness
cannot be established at the same read point, or delay reliance until
older writers have been retired. Version and rebuild the derived data
independently of historical Event payloads and reader lease activation.
Both backends must agree on visibility and rollback, with fixtures for
old Events, interleaved writes, failure/retry and expiration.
[ADR 0005](../adr/0005-storage-and-speed.md#migrations-and-version-compatibility).

## Suggested order and decisions

1. Break out shared entry in the per-command statement budgets and use
   the separately preregistered remote TLS experiment to distinguish
   DB round trips from replay, connection setup and server request phases.
   Account for the separate seat discovery work. Evaluate the two-step
   common entry first, retaining the present proof and transaction
   boundaries. Record an ADR for any change to trusted inputs, freshness,
   revocation or mixed-version protocol behavior.
2. If replay or state fetch dominates, compare a derived replay snapshot
   with a small synchronous projection that can serve several authorized
   reads through shared queries. Keep separate body retrieval if that
   leaves one owner for retention policy. An ADR should record when a projection may
   be trusted for authorization or writes, how it is rebuilt, and what
   mixed-version writers and rollback can do. A cache that falls back to
   equivalent replay can be evaluated independently of that decision.
3. If a measured gap remains after common entry, compare a single
   authenticated request with cross-invocation tickets. Either needs
   evidence that its proof and current checks cover the same concurrent
   seat changes and revocations.
4. Evaluate batched wait reads before changing the waiting contract.
   Prefer small shared batches to command-specific SQL. Consider
   PostgreSQL pipelining only where dependent waits still dominate and
   the same storage operations can be reused. Record
   an ADR for a new notification/catch-up contract or moving authoritative
   domain checks into the database, including SQLite behavior.

This report counts code paths and uses previously recorded statement
counts. It ran no database experiment or application test.
