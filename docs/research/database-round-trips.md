# PostgreSQL exchanges on common CLI paths

Static audit at `16710fc074904dc78c0eca5ce57a4614524c7282` (the checkout's
`origin/develop`). No timing samples were collected. The
[preregistration](../experiments/storage/postgres-cli-round-trips.md) specifies
the isolated remote-TLS experiment needed to turn these counts into attribution.

## Counting rule

Count one sequential application SQL exchange per awaited PostgreSQL statement,
including explicit BEGIN and COMMIT. Q includes SELECT, INSERT, and advisory lock
statements. T is the number of explicit transactions begun, C the number
committed. Standalone Worker authentication SELECTs have implicit PostgreSQL
transactions but no application BEGIN or COMMIT. A is the number of pool
checkouts, before counting driver traffic. These are successful, first-attempt
commands with one selected seat, an already registered/live Worker and reader,
a specified Task for read/write, and a nonempty report page for read.
Let N be all distinct Team IDs in the Ledger, including ended Teams. Having one
selected seat does not bound N. An explicit `--team` still requires finding the
acting Member. Exclude background traffic, retries, and asynchronous Worker
offer/receipt RPCs. The create row assumes the healthy fenced offer path.

| Command | T | Q | C | T + Q + C | A | Composition |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `task create` | 9 | 32 + N | 9 | 50 + N | 14 | D + E + 3R + create write |
| `task write` | 9 | 27 + N | 9 | 45 + N | 14 | D + E + 3R + report write |
| `task read` | 9 | 20 + N | 9 | 38 + N | 14 | D + E + 3R + report bodies |
| `task list` | 8 | 19 + N | 8 | 35 + N | 13 | D + E + 3R |
| `member show` (self) | 8 | 19 + N | 8 | 35 + N | 13 | D + E + 3R |
| `team show` (seated) | 8 | 19 + N | 8 | 35 + N | 13 | D + E + 3R |
| `team show --operator --team TEAM` | 1 | 1 | 1 | 3 | 1 | R with in-memory Operator authentication |

### Evidence for the shared steps

| Step | T / Q / C / A | Source and individual operations |
| --- | --- | --- |
| **R**. One Team history | 1 / 1 / 1 / 1 | [ledger.rs:106](../../packages/storage/src/ledger.rs#L106), [1349](../../packages/storage/src/ledger.rs#L1349), [3526](../../packages/storage/src/ledger.rs#L3526) begin REPEATABLE READ READ ONLY, fetch the range, finish via [line 66](../../packages/storage/src/ledger.rs#L66). Replay is local. |
| **D**. Find the acting seat | 1 / 5 + N / 1 / 3 | Discovery first negotiates ([client/lib.rs:1232](../../packages/client/src/lib.rs#L1232)). Handshake and [DiscoverMemberSeats](../../apps/server/src/workers.rs#L771) each query the Worker registration. The discovery transaction then acquires the writer lock, rechecks registration, selects distinct Team IDs, and fetches one history per ID ([ledger.rs:941](../../packages/storage/src/ledger.rs#L941)). Local observations before/after discovery add no DB calls ([member_credentials.rs:77](../../apps/worker/src/member_credentials.rs#L77)). |
| **E**. Get a fresh Member credential | 4 / 11 / 4 / 7 | One handshake checks registration ([workers.rs:500](../../apps/server/src/workers.rs#L500)); prepare and exchange each repeat registration lookup, R, then a writer transaction: writer lock, registration recheck, MAX(sequence), COMMIT ([workers.rs:306](../../apps/server/src/workers.rs#L306), [819](../../apps/server/src/workers.rs#L819), [867](../../apps/server/src/workers.rs#L867); [ledger.rs:1014](../../packages/storage/src/ledger.rs#L1014)). Prepare and exchange share negotiation but straddle fresh local verification and use a one-use proof ([member_credentials.rs:24](../../apps/worker/src/member_credentials.rs#L24)). Worker registration SELECTs are in [workers.rs:8](../../packages/storage/src/workers.rs#L8), [22](../../packages/storage/src/workers.rs#L22), [181](../../packages/storage/src/workers.rs#L181). |
| Main RPC authentication, then authorization or read | 3 / 3 / 3 / 3 | Formation negotiation and the actual RPC authenticate separately ([client/lib.rs:1933](../../packages/client/src/lib.rs#L1933), [1747](../../packages/client/src/lib.rs#L1747); [workers.rs:500](../../apps/server/src/workers.rs#L500), [374](../../apps/server/src/workers.rs#L374)). Each authentication reloads the Team via R to verify the token against the occupant and current observation. Reads then reload R for the authorized projection ([server/lib.rs:85](../../apps/server/src/lib.rs#L85), [formation_reads.rs:118](../../apps/server/src/formation_reads.rs#L118), [296](../../apps/server/src/formation_reads.rs#L296), [368](../../apps/server/src/formation_reads.rs#L368); [run_reads.rs:398](../../packages/application/src/run_reads.rs#L398)). Writes authenticate in the handler and then reload R for application authorization/retry rules ([server/run_commands.rs:472](../../apps/server/src/run_commands.rs#L472), [654](../../apps/server/src/run_commands.rs#L654); [application/run_commands.rs:774](../../packages/application/src/run_commands.rs#L774)). |
| `task read` bodies | 1 / 1 / 1 / 1 | The report page is selected from the projection, then one batched SELECT fetches retained bodies in its own read transaction. Empty page skips this step. [run_reads.rs:349](../../packages/application/src/run_reads.rs#L349), [report_content.rs:124](../../packages/storage/src/ledger/report_content.rs#L124), [190](../../packages/storage/src/ledger/report_content.rs#L190). |
| `task create` write | 1 / 13 / 1 / 1 | Writer lock, two command lookup SELECTs (index miss then legacy fallback), one fresh history SELECT, five Event activation SELECTs (registration, deferral, ordinary reservation, capacity, fenced reservation v2), three Event inserts (issue, registration, reservation), one command range insert. [ledger.rs:120](../../packages/storage/src/ledger.rs#L120), [2056](../../packages/storage/src/ledger.rs#L2056), [2328](../../packages/storage/src/ledger.rs#L2328), [2535](../../packages/storage/src/ledger.rs#L2535), [2656](../../packages/storage/src/ledger.rs#L2656), [2762](../../packages/storage/src/ledger.rs#L2762); [event_registry.rs:47](../../packages/storage/src/ledger/event_registry.rs#L47), [109](../../packages/storage/src/ledger/event_registry.rs#L109). |
| `task write` write | 1 / 8 / 1 / 1 | Writer lock, two command lookups, report codec activation SELECT, one fresh history SELECT, one Event insert, one body insert, one command range insert. [ledger.rs:581](../../packages/storage/src/ledger.rs#L581), [2410](../../packages/storage/src/ledger.rs#L2410), [2488](../../packages/storage/src/ledger.rs#L2488), [2662](../../packages/storage/src/ledger.rs#L2662); [report_content.rs:67](../../packages/storage/src/ledger/report_content.rs#L67). |

The writer lock is `pg_advisory_xact_lock`
([postgres.rs:288](../../packages/storage/src/postgres.rs#L288)), not an
additional transaction. The inserts use `RETURNING sequence`
([ledger.rs:2000](../../packages/storage/src/ledger.rs#L2000)). Local policy,
in-memory observation, offer reservation and the successful stream send do not
issue SQL. A binding/observation change during post-commit dispatch can add a
deferral write before returning ([registry.rs:489](../../apps/server/src/workers/registry.rs#L489)).
An ordinary reservation without fencing skips the v2 check (one fewer SELECT);
reservation failure follows separate deferral branches.

Member reads enumerate matching contexts and execute E plus the main RPC per
context, after one D ([main.rs:789](../../apps/azami/src/main.rs#L789),
[862](../../apps/azami/src/main.rs#L862)). Seat discovery with zero hits for
unqualified `member show` stops after D. Omitting the Task on read/write adds
a separate E + 3R (28 application exchanges) to infer one held open Task
([main.rs:357](../../apps/azami/src/main.rs#L357)), before the actual command
obtains credentials again. An advancing Team during either credential
snapshot adds one suffix SELECT and, for transitions needing full replay,
one further SELECT ([ledger.rs:1041](../../packages/storage/src/ledger.rs#L1041),
[3448](../../packages/storage/src/ledger.rs#L3448)). Log actual advances during
the trial, including advances from Worker evidence. Retries, rejection and
rollback are separate cohorts.

## Pool and protocol overhead

The pool is built once after a separate startup preflight connect/close
([postgres.rs:217](../../packages/storage/src/postgres.rs#L217)); this preflight
does not recur for each CLI command. The locked SQLx 0.9.1 source
(`sqlx-core/src/pool/options.rs:144–164`) defaults to min 0, max 10,
idle timeout 10 minutes, max lifetime 30 minutes, acquire timeout 30 seconds,
and test-before-acquire. The reaper periodically checks idle age and
lifetime (`pool/inner.rs:525–584`); these are not exact reconnect schedules.
A pool hit can still cost a Sync/ReadyForQuery ping
(`pool/inner.rs:482–497`, `sqlx-postgres/src/connection/mod.rs:205–212`).
Return-to-pool also pings asynchronously before making a connection available
(`pool/connection.rs:275–322`). Count its traffic separately and check for
pool wait when the next checkout overlaps it. Prepared-statement cache misses
can add Parse/Describe/Sync before Bind/Execute and extra type lookups
(`sqlx-postgres/src/connection/executor.rs:23–90,242–251`). Consequently,
T + Q + C is a code count, not a measured wire count or a count of packets.

Defaults permit idle sockets to close and later checkouts to open TCP, TLS,
and PostgreSQL authentication again. The server renews its Ledger reader roughly
every ten seconds plus execution time ([server/lib.rs:190](../../apps/server/src/lib.rs#L190));
recovery, other Worker traffic and readiness checks can also reuse pool sockets.
An idle CLI therefore does not establish an idle pool. Lifetime expiry, peers
closing sockets, and cache misses can still cause cold checkouts. Whether this
actually happens on the requested path and its share of time are unmeasured.

## Candidate ordering

Historical report submission medians were 232.6 ms on the SSH-forwarded
PostgreSQL route and 8.3 ms on local SQLite; report reads were 163.3/7.8 ms.
See the [release timing record](../experiments/formation/release-latency-p2.md#cli-and-service-lifecycle)
and survey finding 5 (`git show fa3ec3a:docs/research/latency-survey-b.md`;
the survey is not present on this baseline). These whole-command values include
different paths and credential/provider work. Their gap is not a DB RTT estimate.

Let r be the observed warm, otherwise idle remote exchange time in ms. These
are exchange-count hypotheses, not measured speedups or commitments.

| Candidate | Expected effect if the hypothesis holds | Invariants |
| --- | --- | --- |
| Read all discovery histories in one ordered query | N queries become one; save about (N − 1) × r for N ≥ 1 and reduce writer occupancy. Measure bytes, replay CPU and memory; preserve bounded consumption on large histories. | Keep the same transaction, Worker revocation check, per-Team validation and fresh binding confirmation. |
| Batch activation lookups and independent inserts inside the existing create transaction | Five gate SELECTs to one (up to 4 × r); three inserts to one (up to 2 × r). Keep each fallback decision and correlate event order with returned sequence IDs. | Same writer lock and durable COMMIT; preserve all codec gates, replay ranges, cancellation and Delivery evidence. |
| One authorized read projection per main RPC where possible | Removing one redundant R saves about 3 × r plus an acquire ping and replay. Retain a written-vs-read distinction: the transactional write-side check stays. Reuse the credential only within the same invocation for inferred Task read/write if it still meets the existing validity checks (up to 19 SQL exchanges). | Authenticate the token, synchronize with current occupancy/observation, keep negotiation capability checks and report-body scope/retention. Test races before removing any read. |
| Keep a small number of DB sockets warm, or consider a bounded liveness-check policy | If observed reconnects dominate, regain the measured connect/setup and cold-prepare cost on affected requests; little benefit on already warm sockets. Idle checkout ping is a separate recurring cost, about r per proven eliminated ping. | Keep max pool size and workload concurrency fixed; preserve disconnect detection and uncertain-write handling. Test idle network drops and DB restarts before changing checkout checks. |

None of these comparisons changes durable commit settings, seat or input fences,
cancellation rules, retry identity, or concurrency. Start with the smallest
query batching change after measuring the baseline and validating the counts.
