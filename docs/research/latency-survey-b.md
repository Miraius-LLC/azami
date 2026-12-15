# User-visible latency survey

Source review on 2026-12-15 at `16710fc`, equal to the checkout's
`origin/develop` ref. This survey uses recorded measurements only. It adds no
timing samples, implementation, or experiment registration. A configured
interval or deadline is a code fact, not an observed delay or a latency bound
for a whole user operation.

## Waits along the user path

| Boundary | What advances it |
| --- | --- |
| CLI invocation to request | The CLI parses arguments and builds a runtime for commands that execute. A seated Task command also resolves configuration, verifies the local pane and obtains Member credentials before issuing its main request. See finding 5. |
| Task requested to committed Task and dispatched offer | The server authorizes the command and attempts to reserve a stream slot while writing the Task and Delivery. Successful dispatch follows the write, and rechecks connection generation and observation revision. A committed Task can outlive the reserved connection. A binding or observation change can require a separate deferral write before the create response. `packages/application/src/run_commands.rs:394–426`, `apps/server/src/run_commands.rs:494–542`, `apps/server/src/workers/registry.rs:472–540`. |
| Offer to prompt visible in the pane | The Worker receives over its stream, constructs the input gate, then invokes delivery. The fresh observation and admission steps, provider submission, visible prompt, hook and durable Receipt are separate boundaries. The existing [Codex preregistration](../experiments/decisions/defer-codex-delivery-stage-measurement.md) already covers them, including idle versus busy sessions and create-call wall time. No separate experiment is proposed here for that path. `apps/worker/src/connection.rs:598–620`, `apps/worker/src/delivery.rs:849`. |
| Temporarily deferred Delivery to eligible retry | The recovery loop schedules scans at one-second intervals after the preceding scan, and recheck/reoffer work can add wait. An active reoffer can wait on verified outcome with bounded backoff. These are recovery-path timings. The normal reserved offer can be sent directly after the Task commits. The existing [idle recovery cost record](../experiments/server/idle-delivery-recovery-cost.md) covers idle SQL and CPU cost, not how long a particular deferred Task takes to become visible. `apps/server/src/workers/registry.rs:523,980–982,1030–1069`. |
| Report submission to readable Report | `task write` obtains Member credentials and submits the Report. The server writes the Event and retained body together and responds after the write completes. A fresh authorized `task read` can read the committed result. A coordinator already running `task wait` must reach that Task on a later read and may surface the observation before the coordinator reads the body. See findings 1–3 and 5. `apps/azami/src/main.rs:694–729,747–749`, `apps/server/src/run_commands.rs:654–688`, `packages/storage/src/ledger.rs:575–599,2328–2336`, `apps/cli/src/task_wait.rs:199–216`. |

A Task acknowledgement, an accepted offer, a visible prompt, a Receipt and a
Report are different events. The prior [Delivery study](delivery-timing.md)
records reports of 4–10 seconds to start and longer waits for busy panes, without
a sample count or fixed start/end observation. That is evidence of a reported
symptom. It cannot rank the native stages or establish the frequency of a delay.

## Findings in review order

### 1. Slow writes can delay other users and interrupt service

**Facts.** Both Task and Report command writes share the Ledger write
transaction. SQLite uses `BEGIN IMMEDIATE`. PostgreSQL takes a transaction
advisory writer lock. The storage result is returned after commit on success.
Reader renewal takes the same writer path. The local serving lease is 30 seconds,
and the server sleeps 10 seconds between renewal attempts, following completion
of the previous attempt. Renewal is bounded by the current lease and can extend
it only after the transaction finishes. Expiry returns 503 to new guarded
requests, and a renewal failure starts draining. The current server logs the
failed renewal stage, elapsed time and budget when available.
`packages/storage/src/ledger.rs:66–74,120–145,2328–2336`,
`packages/storage/src/ledger/event_registry.rs:15,297–308,331–364,376–413`,
`apps/server/src/lib.rs:180–212,645–670`.

**Recorded incident.** One [slow COMMIT and reader-expiry incident](../experiments/server/ledger-reader-expiry-incident.md#corroborating-source-investigation)
contains a 19.984 s COMMIT warning and a 10.498 s interval from drain start to
listening again. Those are different intervals. The record does not identify
the transaction behind that warning or establish a storage, network, thermal
or load cause. It has no comparable cohort or request-level denominator.
This is the incident documented on 14 Dec. No evidence was examined to
verify whether the new report of slow COMMIT refers to the same incident.

**Inference and triage.** High severity. Commands, Reports and Worker
reconnection can all be delayed, and service can become unavailable. Confidence
is high for the code coupling and recorded outage. The cause and frequency are
unknown. Reviewing existing diagnostic evidence is small work. A repeatable
contention study is medium, while changing the transaction or reader admission
contract would be large. This overlaps 3 because projection work can extend
time spent inside the writer transaction, and 4 when Worker RPCs await the same
server. Attribute lock wait, transactional work and commit separately before
choosing a fix.

### 2. An idle coordinator can wait for the next report poll

**Facts.** `task wait` polls report pages serially across Tasks. While idle it
starts with a 250 ms delay and doubles toward five seconds divided by the number
of targets. A single idle target can therefore sleep for up to five seconds
between reads. A multi-target sweep also includes each read and local binding
verification, so five seconds is not an end-to-end bound. New observations or
unfinished pages remove the idle delay. The waiter reuses the reader but checks
the local pane again before reading. A direct `task read` does not wait for that
poll schedule. `apps/azami/src/main.rs:747–749,2341–2455`,
`apps/cli/src/task_wait.rs:106–121,154–205`.

**Inference and triage.** Medium severity. A Report can already be committed
while an idle coordinator is still waiting. The schedule is known, but the
typical delay and how often it matters are unmeasured. Clarifying the two
commands is small work. A changed wait policy would require medium effort and
evidence about read load. This overlaps 3 and 5 through the time required by
each poll. Start the visibility clock at committed Report, not at sender CLI
invocation, to separate this wait from sender startup and storage.

### 3. Progress cursors do not bound the history work of report polls

**Facts.** Each report read loads Team Events and replays the projection for
authorization before filtering by Task and sequence. It then fetches bodies
for the returned page in a separate read transaction when the page has entries.
The wait cursor remembers consumed sequences locally. The server page token is
separate and can be empty after the last page, so the next sweep may request
older Report pages again. Writes also read and replay Team history in the
write transaction for bound Member commands. Report reads do not take the
Ledger writer lock. `apps/cli/src/task_wait.rs:106–113,161–179,203–205`,
`apps/server/src/formation_reads.rs:368–397`,
`packages/application/src/run_reads.rs:349–429`,
`packages/storage/src/ledger/report_content.rs:124–141`,
`packages/storage/src/ledger.rs:78–86,106–118,2328–2336,2762–2824,3518–3555`.

**Inference and triage.** Potentially high severity on large or active Teams:
a waiting coordinator can generate repeated history work, and an unrelated
writer can spend longer waiting if write-side replay holds the lock. High
confidence in the repeated work, low confidence that it dominates a given
request or contributed to the incident. A Team-size comparison is medium
effort. A change to replay or authorization is large because compatibility,
current seat authority and Report visibility must stay intact. This overlaps
1 for lock hold time and 2 for poll amplification. Compare short and long
histories at the same Report count and polling state.

### 4. Worker observation is event driven and can lag under churn

**Facts.** Herdr pane events trigger a fresh snapshot, and an event received
during a snapshot invalidates that attempt. A stable snapshot is sought for up
to eight attempts inside a two-second budget. Exhaustion produces a gap.
The Worker resubscribes with backoff and sends observation reports sequentially,
awaiting each server reply. The default five-second Worker heartbeat renews
the connection independently of the observation updates. The default
observation retry delays start at 100 ms and cap at two seconds. The server
observation endpoint takes the same admission mutex used by bind and input
admission, which await storage with that mutex held.
`plugins/herdr/src/observation.rs:23–27,42–79,92–120,137–175`,
`apps/worker/src/host.rs:110–140,168–207`,
`apps/worker/src/connection.rs:536–557`,
`packages/config/src/worker_deployment.rs:28–37`,
`apps/server/src/workers.rs:921–965,973–1005`.

**Inference and triage.** Medium severity during pane churn or server delay:
picker or seat information can lag and Delivery can defer when a binding is
no longer current. High confidence in the event and recovery paths, unknown
frequency and freshness distribution. A separate pane-change-to-server-view
study is medium effort. Removing continuity checks or reworking cross-RPC
ordering would be large. This overlaps 1 through server-side waiting and 5
through snapshot mechanics. It also overlaps the existing Codex study at
observation on the Delivery path. A separate observation study would use
pane changes with no Task Delivery in flight.

### 5. Seated CLI setup combines process startup with local and remote work

**Facts.** One-shot commands parse and initialize a Tokio runtime. The seated
path loads local configuration, observes the current binding, prepares a
Member credential, rechecks that binding after preparation, and exchanges the
credential before the main operation. A Report can also retry recovery under
a bounded client deadline. These phases are distinct from the main Task or
Report request. `apps/azami/src/main.rs:39–87,689–729,1127–1144,1192–1220,1269–1317,1777–1811`,
`apps/worker/src/member_credentials.rs:24–55,107–117`,
`packages/client/src/lib.rs:1616–1724`.

**Recorded measurements.** In the [release fixture](../experiments/formation/release-latency-p2.md#cli-and-service-lifecycle),
historical result-report command medians were 8.3 ms with local SQLite and
232.6 ms on the PostgreSQL route through SSH forwarding. Historical report-read
medians were 7.8 and 163.3 ms. The first provider snapshot split the report
median into 5.7/2.7 ms and 18.4/212.7 ms respectively. Separately aggregated
medians do not necessarily sum to the whole-command median. The segment
after snapshot includes
additional observations, credentials, RPC and output. These are fixture
and topology results from an earlier revision. The [loopback Connect client
trial](../experiments/client/connect-latency.md#outcome) did not resolve a
shared-client median or p95 effect beyond its A/A variation.

**Inference and triage.** Medium severity for frequent commands on a slow
route. Confidence is high that preparation adds operations, low that process
startup, TLS, a particular request or a DB backend explains current wait.
A controlled start-to-output breakdown is medium effort. Changing credential
exchange would be medium to large and must retain verified binding. This
overlaps 1 on RPC/DB tails, 2 on waiter refreshes and 4 on provider snapshots.
It also overlaps registered Codex timing at Task creation. Use Report
submission and direct Report read for any separate CLI study.

## Options for decision

- **Do.** Prioritize attribution for a recurrence of the server stall using
  existing renewal-stage diagnostics and already authorized DB/host evidence.
  Keep writer acquisition, transactional work and commit separate. Verify the
  result of the original command before any resubmission. Explain to
  coordinators that direct `task read` and an idle `task wait` observe Reports
  differently. These steps can narrow the next decision without a product
  change.
- **Defer.** Consider measuring report polling and history work together if
  operators repeatedly observe late results on large Teams. Consider Worker
  observation freshness if pane changes repeatedly produce stale views or
  deferrals. Reopen CLI startup attribution if matched Report write/read
  examples show the client preparation span to be material. Resume native
  Codex Delivery attribution under its existing record once its disposable
  fixture is available. Any new trial needs preregistered clocks and
  boundaries, fixed input and topology, same-condition A/A, a decision
  threshold, preservation of unsuccessful attempts, and recorded evidence
  under the [experiment contract](../experiments/README.md). Queue heavy
  work through the shared check window before starting.
- **Decline.** Avoid a blanket database switch based on the forwarded-route
  comparison, faster heartbeat as a proxy for pane freshness, or a shorter
  polling interval based only on an idle upper bound. These changes target
  unproven causes or add load. Skipping commit, input fencing, or binding
  checks would change correctness and cannot qualify as a latency comparison
  with equivalent outcomes.

Verification consisted of reading the assigned task, pinned source and
existing experiment and incident records, and checking the document.
No live service probes, live inspection, tests, workspace checks or benchmarks
were run. No new performance claims were made.
