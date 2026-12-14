+++
date = "2026-12-15"
topic = "storage"
trial_kind = "latency"
title = "Attribute CLI latency to remote PostgreSQL exchanges"
status = "On hold"
reason = "Static counts and a measurement plan exist. The isolated remote TLS fixture and instrumented builds are pending."
revisit_when = "Use the registered one-seat fixture on a disposable server VM and separate TLS PostgreSQL host. Reconcile the exchanges in the baseline, quantify the A/A spread, then test one candidate against the registered latency and correctness criteria."
+++

# CLI round trips to remote PostgreSQL

## Preregistration

**Draft, no samples collected.** Targets: [pool construction and writer
lock](../../../packages/storage/src/postgres.rs#L217),
[seat discovery and credential revalidation](../../../packages/storage/src/ledger.rs#L941),
[command transaction](../../../packages/storage/src/ledger.rs#L2298),
and [CLI execution](../../../apps/azami/src/main.rs#L295). The
[static audit](../../research/database-round-trips.md) registers the expected
counts and branches.

**Question and decision.** What fraction of one command is spent awaiting
sequential remote DB exchanges, lock/commit execution and cold connection
setup? The first proposed A/B factor is batching the activation checks on
the healthy fenced `task create` path within the existing transaction.
Settle attribution in baseline first. Test pool settings only in their own
paired trial if cold setup is material. Primary metric for the first A/B is
spawn-to-complete `task create` monotonic elapsed time with warmed DB pool.
Adopt only if the candidate reduces the audited exchange count, the median
paired gain is at least 10 ms and exceeds the largest absolute A/A paired
delta for the same cell, and outputs and safety checks match. Investigate
p95 regression above that A/A spread before adopting. If the gain is inside
noise, record the comparison without adopting. Remaining command/cold
estimates and tails are descriptive at these sample counts.

**Environment and resource request for ai-lab.** Reserve an isolated Linux
server VM and a separate disposable PostgreSQL host connected by TCP with
certificate-verified TLS. Match the deployment's network placement, routing
and TLS/authentication mode without involving its infrastructure or data.
Use PostgreSQL 19 unless the lab records a different production-equivalent
major before timing. Provide a disposable database/role with migration and
test permissions, lab DNS and CA, and local scope for observing connection
and statement metrics. Provide one isolated Worker/Herdr environment with
two pre-seated fixture panes, synthetic content and separate credentials,
a coordinator and a recipient. Pin VM CPU and memory and reserve DB host
capacity for one experiment. Record host roles, OS, CPU assignment, load,
versions, toolchain, TLS mode, fixture manifest, build profile, limits and
binary/image digests before running. No production server or Ledger is a
target. Keep max connections, background service settings and concurrency
fixed. Any extra tracing and instrumentation must match between arms.

**Fixture and entry points.** Start each cell with the same synthetic Ledger,
a verified live Worker, a single active seat for each test pane, one Team
with open Tasks and a retained Result, no pending work from previous rounds,
and activated codecs. A second baseline fixture adds nine ended Teams to
test discovery scaling, keeping the active Team identical. Record generation
steps and SHA-256 before timing. For writes, restore equivalent starting
state outside each pair's timed windows, or use identically pre-generated
disjoint fixture slots with equal histories and normalizations. Reject a
sample if its pre-state differs. Use no automatic shell retries.

| Command (each uses `azami --json`) | Input and placement |
| --- | --- |
| `task create --team "$team" --member "$recipient" --summary "Read fixture" --acceptance "Return fixture marker" --command-id "$id"` | Coordinator; empty stdin; ready fenced offer. Verify one issued Task, one Delivery and one reservation. |
| `task write --team "$team" --task "$task" --kind result --command-id "$id"` | Recipient; fixed `fixture-result\n` on stdin. Verify committed Event and retained body. |
| `task read --team "$team" --task "$task"` | Coordinator; fixed nonempty first page. |
| `task list --team "$team"` | Recipient; fixed first page with work and cancellation evidence. |
| `member show` | Recipient with exactly one seat. |
| `team show --team "$team"` | Coordinator; repeat separately with `--operator` as attribution control. |

Use fixture-generated immutable IDs and a fresh write ID per measured command.
Normalize only proven fixture-specific IDs, timestamps and volatile ages for
parity, keeping value relationships, task ownership, visibility, Result and
Delivery status, and all exit/error codes. Confirm cancellation visibility
and no extra Delivery; test identical retry, unknown COMMIT response,
superseded seat, revoked Worker, cancellation/input race and inactive codec
separately before interpreting speed results. Run real CLI and server for
timed work. Confirm the fixture's synchronous reserved offer; internal
Worker delivery and input are separate timing boundaries.

**Clocks and attribution.** Use one Rust monotonic timer around CLI spawn
through output and exit, and monotonic server spans correlated by a fixture
invocation/RPC ID. Record each phase: local discovery and provider checks,
negotiation and each RPC, server authorization/replay/serialization, pool wait,
new connection (TCP, TLS and authentication, separately where observable),
BEGIN, individual SQL operations, writer lock, COMMIT, and async release
pings. Tag backend connection identity (synthetic ID or backend PID) and
whether reused, with per-operation cache miss and protocol exchange counters
in a diagnostic run. Use a pinned Rust SQLx diagnostic build where public
hooks do not expose the boundary; preserve the same transport and driver
path. Reconcile with disposable PostgreSQL statement/connection counters
and server-side statement timings, recognizing those omit protocol pings.
Packet timing can corroborate encrypted connection setup, but packet counts
are not SQL round trips. Do not collect payloads or credentials.

Measure one warm same-driver SELECT 1 on a held TLS connection before and
after each block, plus transport RTT from socket metrics where available.
That one-exchange reference includes minimal DB execution and scheduler
latency. Compare it with observed application exchange spans and server-side
SQL durations; lock waits, row transfer, decode and COMMIT I/O remain distinct
costs. Attribute connection/setup only when a new socket is observed. Record
the union of awaited spans on the server critical path and report residual
CLI/RPC time. Do not add overlapping or detached spans, subtract remote
timestamps from the VM clock, or infer RTT by dividing CLI time by SQL count.
Use A/A and a separate identical-build instrumentation-on/off check to assess
marker overhead. For clean wall timing use the same low-overhead boundary
markers in both arms; use detailed protocol tracing in separate paired cohorts.

**Warm, cold and idle cohorts.** Warm up each build and workload for five
untimed commands or until reused identities and prepared-cache hits are
observed. Record a warm miss if that condition is not met. For cold controls,
restart only the disposable server outside the timed window, verify Worker
readiness, record actual connection creation at startup and in the first
invocation, and separate cold prepared-cache state from cold TCP/TLS.
A restart alone does not ensure a CLI-path cold connect. To reproduce a pool
miss after readiness, close the experiment's identified idle backend sockets
outside the timed window and observe the next connection; record if renewal
gets there first. Observe natural expiry separately with no CLI traffic across
an 11-minute idle window and a 35-minute connection age window, keeping
reader renewals, Worker and normal probes fixed. Log connection close/open
and identify which caller used each connection. Never suspend renewal or
count an artificially closed connection as evidence of natural reaping.

**Sampling and stop rules.** Unit is one command invocation, with one in
flight at a time. Proposed baseline schedule is 20 A/A pairs per warm command
at N=1, 20 warm discovery scaling pairs at N=10 and 10 first-command cold
pairs for report write/read (others pending this attribution). First A/B
uses 20 warm create pairs at N=1, alternating AB/BA. Report attempted,
completed and failed counts, timing ranges and p50/p95/p99 in ms, paired
deltas and maxima, query counts and connection-hit/miss counts. The small
tails are descriptive only. Plan up to one four-hour isolated slot including
idle controls. Check host load below allocated vCPU count, no competing heavy
work, eligible reader and verified Worker before each block. Stop on a
correctness violation, mismatched route/TLS, inability to isolate data or
attribute exchanges, sustained host contention or time budget. Retain failed,
interrupted, and unexpected reconnect cases with a reason; do not silently
replace samples. Amend the preregistration before measuring changed criteria.

## Conditions

Baseline source `16710fc074904dc78c0eca5ce57a4614524c7282`. Candidate commits,
harness revisions and build hashes pending; machine conditions not yet
observed. Pin them in this record before any trial. Shell, Bun TypeScript or
Rust only for harness work. Use an experiment-owned DB, test credentials and
synthetic data. Preserve raw per-invocation journals, version/settings
manifest, connection and query counts, failure records and SHA-256 digests in
durable experiment storage. Link the paths here, and record fixture teardown
and the disposition of originals.

## Results

Not measured. Zero paired samples. A/A spread, A/B effect, production-like
RTT, reconnect rate and machine dependence are undetermined. No originals
or SHA-256 exist for this experiment yet. Historical route observations in
the static audit are contextual evidence.

## Decision

On hold. The audit identifies places to measure and candidates to compare.
It does not establish a speedup or a pool-setting change.

## Revisit conditions

Once the isolated VM/TLS PostgreSQL and Worker fixture exist, pin the harness
and builds and run the baseline. Reconcile per-RPC counts and actual
reconnects first. Proceed to the paired warm create comparison only with
equal results and acceptable A/A spread, using the registered exchange-count,
10 ms and safety criteria.
