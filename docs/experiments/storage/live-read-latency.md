+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Attribute seated command latency across CLI, RPC and PostgreSQL"
status = "On hold"
reason = "Idle history replay was identified and addressed first. Deployment TCP timings weaken the case for large network RTT as the cause of the observed latency."
revisit_when = "After page reuse is deployed, measure residual client and Server latency. Reopen round-trip work if correlated Server spans and warm same-driver SQL timings show a material remaining cost."
anchor = "results"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Open the initial 40 ms database-link fixture"
status = "Stopped"
reason = "The original setup deadline expired during disposable Team creation, before any timed command."
revisit_when = "Start a fresh database with the expanded setup-only deadline, and retain the original uncertain outcome."
anchor = "stopped-setup"
+++

# Seated command latency from CLI to PostgreSQL

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/live-read-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/live-read-latency).

## Preregistration

Use the deployed revision, `df164d9f`, for numeric timing probes. Prepare
a disposable source archive, leaving product code in the worktree
unchanged. Record per-command wall time and local authority, each RPC,
and each connection including TLS where used. Protect names,
addresses, arguments, credentials and response bodies. Verify the
fixture's observable exit and result in every measured operation.

The live cohort is limited to 20 invocations of each read-only command.
Interleave Team status, first-page Task list and Message Command ID
lookup. Use 12 samples each and an isolated `--version` startup control.
Use a known sender-owned Message if available. An unknown synthetic
Command ID is an explicit negative lookup cohort otherwise. Never send
a live Message. Measure only the CLI boundary on live infrastructure.
Record the supplied live baselines separately.

For the disposable release fixture reuse the 10,000-Event Team and
verified synthetic panes from the
[writer experiment](ledger-lock-contention.md). Include successful
sender receipt lookup and same-Team Message submission. Count Server
RPCs, SQL statements, transaction boundaries and query elapsed time from
correlated Server spans. Use PostgreSQL 19 over loopback and measure a
warm, single-connection SELECT 1 reference. Account separately for
pool/driver overhead, lock wait, replay and serialization where
observable. Preserve monotonic clocks within each process and subtract
only correlated elapsed intervals.

Interleave 0, 2, 15 and 40 ms additional RPC round-trip delay in the
disposable path. Split each delay across request/response around the
actual transport. Measure requested versus realized time to identify
timer rounding. This isolates serial RPC sensitivity and excludes
added TCP/TLS handshake delays, packet loss, queueing and retransmits.
If practical, separately vary the database link using a disposable
loopback proxy. A fit to live numbers establishes plausibility only.
Record all measured and stopped attempts, numeric originals and SHA-256
with the generated index.

## Conditions

The installed CLI reported the pinned revision. The disposable build used
the same release profile and numerical probes. The live cohort interleaved
12 profiled and 4 installed-control calls per operation with the same
verified seat. A known sender-owned Command ID was unavailable, so the
live lookup used an intentionally unknown Command ID and verified
`message_outcome_unavailable`. The disposable lookup used a successful
recorded Message. Sending ran only against a disposable Ledger and used
same-Team routing. The live figures supplied before the run (median of
10 calls) were 569 ms for Team status, 636 ms for Task list and 1,276 ms
for a prior Message lookup. Those are a separate cohort.

The lab used local PostgreSQL 19.0, loopback HTTP and a synthetic Worker.
There were 8 samples per operation per API cell and 4 per operation per
database cell. The ordinary database baseline used a direct local link.
The separate database series ran through a loopback TCP relay. The API
series rotated the delay order. The database cells ran in ascending order
against fresh databases with equivalent input. A 10,000-Event Team was
seeded through the direct database link before each timed cell.
The one-minute lab load was between 26 and 30 at the original cell starts. Timing
differences in the installed controls establish that the live sample is
variable, and serve as a check on scale rather than a paired estimate of
instrumentation overhead.

### Stopped setup

The [numeric traces, checksums and generated summaries](fixtures/live-read-latency/evidence/)
record the probe boundaries, process statuses, measured delays and
binary hashes. The first overlay setup failed to apply a duplicated
test-harness marker, and the incomplete compile failed. Fixing the probe
resolved both before any live or fixture command samples. The first DB
40 ms attempt reached its 1,200 ms fixture-only Team creation deadline
before timed observations and returned `client_outcome_unknown` on that
disposable database. Preserve the stopped attempt. The revised fixture
allows up to 10 seconds for DB setup, the same limit already used in the
timed phases. The 40 ms cell starts with a fresh database and never
reissues that uncertain write.

## Results

### Live client

Times are medians of per-invocation totals in milliseconds, and counts
were constant within the profiled cohort. The RPC duration includes
connector time. The remainder column removes that time for each sample
before taking its median. The residual local column includes process
startup, other local configuration/work, scheduling outside RPCs, and
rendering. It removes Herdr, credential-store and RPC intervals. Row
medians need not sum. No live Server timing or database access was
required to capture these samples.

| Operation | Wall median / p95 | Herdr observations / ms | Worker credential-store reads / ms | New TLS connections / ms | RPCs / ms | RPC after connector | Other local |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Team status | 481 / 737 | 2 / 3.9 | 1 / 0.09 | 1 / 51.6 | 2 / 468 | 401 | 13.2 |
| Task list | 464 / 588 | 2 / 3.9 | 1 / 0.08 | 1 / 18.3 | 2 / 387 | 372 | 12.8 |
| Message lookup, unknown ID | 920 / 1,398 | 5 / 10.8 | 3 / 0.24 | 3 / 72.0 | 6 / 879 | 725 | 11.8 |

Installed-control medians in the same window were 471/390/1,102 ms.
Process startup and trivial output by `--version` took 8.8 ms median over
16 calls. Across the 60 TLS connections, connector spans ranged from
4.9 to 103.7 ms, with a 19.3 ms median. The connector span combines name
resolution, TCP, TLS and scheduling where applicable. The majority of
time remains in the application RPC after that boundary. An individual
Herdr observation reached 228 ms, so local delays can contribute to the
tail. No clock or scheduling signal in the trace attributes that sample
to a specific cause.

The current shared entry issues `PrepareFormationEntry` and
`ExecuteFormationEntry` with the same transport
([CLI](../../../apps/azami/src/formation_entry.rs#L13),
[client](../../../packages/client/src/formation_entry.rs#L93)).
Message performs Handshake, DiscoverMemberSeats, a second Handshake,
PrepareMemberCredential, ExchangeMemberCredential, and TeamMessage. A
new Message uses TeamMessage twice, adding a seventh RPC and a fourth
connection in the lab
([CLI orchestration](../../../apps/azami/src/team_messages.rs#L45),
[legacy exchange](../../../apps/worker/src/member_credentials.rs#L24),
[client transport construction](../../../packages/client/src/team_messages.rs#L61)).
The CLI resolves the Worker credential from its local store and uses the
saved provider socket record when needed. It makes the timed authorization
RPCs to the Server and connects directly to Herdr for observations. Under stable pane
state each observation asks for an event subscription and a session
snapshot on separate Unix sockets. Relevant incoming events can cause
additional snapshots
([Herdr subscription and stable snapshot](../../../plugins/herdr/src/observation.rs#L145)).
That gives a minimum four Herdr requests for each shared-entry read and
ten for each Message lookup/send. The trace counts observations, and
does not count internal snapshot retries.

### Disposable server and database

Direct baseline on loopback. SQL count is application SQL plus one
implicit BEGIN per logged COMMIT. SQL aggregate is the per-command sum
of SQLx statement elapsed time. Median statement time is pooled across
logged statements for the command. Those durations include waiting for
rows and database execution and can exclude transaction setup and pool
work. A warm `SELECT 1` on a single direct psql connection had a 0.023 ms
median after the first call. Neither that floor nor a command's
per-statement median represents the live database RTT.

| Operation | CLI ms | Herdr / credential-store ms | Connector / RPC ms | RPCs / new connections | Server handler ms | SQL exchanges | SQL aggregate / statement median ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Team status | 62.5 | 0.405 / 0.052 | 0.143 / 52.0 | 2 / 1 | 51.4 | 13 | 33.7 / 0.102 |
| Task list | 63.3 | 0.427 / 0.050 | 0.143 / 52.4 | 2 / 1 | 51.8 | 15 | 34.0 / 0.087 |
| Message lookup, recorded | 84.1 | 0.842 / 0.131 | 0.352 / 72.7 | 6 / 3 | 71.2 | 34 | 37.8 / 0.077 |
| Message send to local seat | 87.3 | 0.810 / 0.137 | 0.457 / 75.8 | 7 / 4 | 74.2 | 58 | 39.2 / 0.063 |

Team preparation/execution accounted for 5/8 SQL exchanges, and Task
list for 6/9. Message Handshakes together contributed 2, seat discovery 5,
and preparation and exchange 9 each. Its lookup action added 9. Send's
two actions contributed roughly 33 combined. Protocol-level parsing,
driver queuing and SQL replay cost can make sensitivity to DB link
delay larger than the application query count alone predicts. The
Server middleware wraps the handler including SQL and replay
([Server timing boundary](../../../apps/server/src/lib.rs#L249)).
The difference from aggregate SQL spans still contains Rust replay,
authorization and serialization, unlogged transaction work, and pool
cost. The experiment does not assign individual costs to those parts.

### API delay only

| Target RTT added | Realized time per RPC, approximate | Team status | Task list | Message lookup | Message send |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 ms | 0 ms | 63 | 63 | 84 | 87 |
| 2 ms | 5.1 ms | 73 | 73 | 115 | 126 |
| 15 ms | 20.8–21.5 ms | 104 | 106 | 210 | 236 |
| 40 ms | 45.3–45.6 ms | 159 | 166 | 362 | 418 |

The Tokio waits overshot the nominal delays on this host. The realized
values come directly from the measured timers. Even the higher realized
40 ms cell reproduces only part of the live gap. It delays RPC data at
application boundaries while preserving the HTTP connection count.
It cannot reproduce slower TLS handshakes, route changes, loss, or
retransmissions.

### Database delay only

| Target RTT added | Warm `SELECT 1` median | Team status | Task list | Message lookup | Message send |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 ms | 0.068 ms | 63 | 66 | 86 | 92 |
| 2 ms | 2.677 ms | 98 | 106 | 201 | 273 |
| 15 ms | 17.754 ms | 372 | 408 | 895 | 1,387 |
| 40 ms | 44.333 ms | 844 | 922 | 2,158 | 3,297 |

With the 15 ms target, the median logged SQL operation cost about 17.8 ms
across all four commands. Server handler medians were 358/390/875/1,369
ms in table order. The larger sensitivity than the API-only cells
is consistent with 13–58 application SQL exchanges per command.
A proxy with no injected delay had a 0.068 ms warm reference. That is a
control for relay overhead at the measured boundary.

In the successful 40 ms cell the median logged statement took about
44.4 ms. Summed Server handler medians reached 823/904/2,142/3,277 ms.
The 15 and 40 ms cells bracket the supplied live reference for all
three read paths. No combined API/DB arm was needed to establish that
the database link alone can reproduce the scale. Numerical agreement
does not establish the source of delay on the live deployment.

## Decision

The application RPC/Server interval dominates the observed live reads.
CPU scheduling and local Herdr can contribute to slow samples, and the
TLS connector has a measurable cost. The API-only artificial delay
does not reproduce the gap. A database link with tens of milliseconds
of injected latency can produce the measured magnitude in the lab.
The deployment follow-up changes the interpretation of that sensitivity
test.

### 2026-12-16 deployment follow-up

The deployment operator measured 1.2 ms median to open a TCP connection
from the Server to its database, including roughly 0.75 ms of shell
overhead. The measurement covers connection setup. Warm SQL query
RTT was outside its scope. These timings provide evidence against
treating the laboratory's 17.8–44.3 ms database-link cells as representative
of production network delay. The injection results remain valid as a
sensitivity test.
The medians of three 25-call groups ranged from 1.16 to 1.31 ms.

The same observation found roughly 112 GiB of ingress over 20 minutes
and sustained Server CPU even without foreground reads. Ingress by
connection was unavailable. The [idle history experiment](idle-history-reads.md)
localized the fixture's large idle reads to deferred Delivery and
cancellation discovery. The
[page restoration trial](restore-team-once.md#decision) adopted a
reduction in those reads first. The candidates below retain the
original ranking under the laboratory's injected delay.

Ranked candidates for separate measurement. Line ranges estimate
product Rust changes, excluding tests and wire generation. The
estimated savings overlap and must not be added.

1. **Remove the separate legacy credential exchange from Message paths
   by using shared verified command entry.** The two Handshakes, seat
   discovery and prepare/exchange contribute five RPCs and 25 SQL
   exchanges before the Message operations. Reuse the existing scoped
   proof with current authority checks and target resolution. A first
   design target is three fewer API RPCs and 10–20 fewer application SQL
   exchanges per Message command, around 180–380 ms at the demonstrated
   DB delay including saved API turns. Estimate 100–170 Rust lines plus
   wire changes. Preserve original sender authority, opaque Command ID,
   commit reconciliation, and independently observed Delivery. No change
   to the write's final lock or authority boundary is implied.
2. **Reuse a checked status snapshot at execution.** Team status and
   Task list consume the scoped proof in a separate placement check
   before loading the authorized read again
   ([read dispatch](../../../apps/server/src/workers/formation_entry.rs#L1006),
   [final checked snapshot](../../../packages/storage/src/ledger/member_entry.rs#L359)).
   For a pinned Team, evaluate proof and scope against the snapshot used
   to authorize the returned data. This could eliminate about 3–5
   application SQL exchanges and one history replay, for 50–90 ms at
   the demonstrated DB delay before counting replay savings. Estimate
   45–75 Rust lines. Preserve full seat-set checks when selectors can
   enumerate, placement Event identity, revocation and the final live
   observation.
3. **Share the existing transport across a Message invocation.**
   Lookup made three connections and send made four under the stable
   route. Reuse the command's existing HTTP client across Worker
   discovery, exchange and Message requests with their original
   credential headers. This could remove two or three connector
   handshakes without dropping RPC/auth checks. The measured lookup's
   combined 72 ms connector median includes one connection that must
   remain. A 20–60 ms reduction is a hypothesis for the live path.
   Estimate 25–55 Rust lines. Preserve retry and connection-replacement
   behavior. The earlier
   [Connect transport trial](../client/connect-latency.md#trial-record)
   found no loopback win, so compare this only on a representative
   certificate-verified link.

## Revisit conditions

Measure the remaining command latency after page restoration is deployed.
If it remains material, pair a live client profile with monotonic Server
timing and a warm, same-driver SQL reference. Reopen round-trip work
when that paired profile attributes a material share of the remaining
latency to exchanges. Use the isolated API and DB cells to evaluate
one change at a time.

The disposable release harness built and completed the API series and all
four final database cells. The live read-only cohort completed 48 calls.
Documentation links, generated indexes, shell syntax and the evidence
manifest were checked. The full workspace check was outside this trial.
