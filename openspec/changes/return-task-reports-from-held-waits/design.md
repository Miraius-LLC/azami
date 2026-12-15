# Design

## Context

On the pinned fixture, a Result committed just after a capped poll took
4.98 seconds from write exit to wait exit. Each idle batch costs one RPC
and four PostgreSQL exchanges. A separate CLI needs two RPCs and 20
exchanges to read its first nonempty body page. See the Report-write
cohort in the Formation hot-path experiment on the research branch.
Research commits `b76a0eda` and `1642d535` retain the raw timings and
shorter-poll comparison. The prepared reader already authorizes one Team, pins placement, and
visits up to eight Tasks per batch. The CLI owns matching and positions.

## Goals / Non-Goals

**Goals:** Respond to a committed Report without waiting for the next
periodic poll, return the exact matched body in the same invocation,
and preserve placement, report privacy, deadline and Server drain.

**Non-goals:** A persistent watcher, mixed-version operation, a new CLI
command, a new database query transport, or an optimization shared by
unrelated reads.

## Decisions

### Publish a Team wake after commit

Both direct and prepared Report submission reach
[`submit_report_with_authority`](../../../apps/server/src/run_commands.rs#L1004).
It returns only after the application write succeeds. Publish a wake there
after successful return from the write, before encoding the response.
An acknowledged same-ID replay may wake again, which coalesces and cannot
create a Report. Rollback and ambiguous acknowledgement need no extra
transaction work. A committed Report whose signal is missing is found
by the periodic read. The signal carries no Report content.

The existing `observations_changed` watch in
[`WorkerConnections`](../../../apps/server/src/workers/registry.rs#L133)
tracks a Worker generation and Herdr observations. Its events are unrelated
to Report commits, and the reporter and watcher may use different Workers.
There is no existing report-commit signal to reuse. Reuse Tokio
`watch` semantics and the existing Server-phase watch. Share a small
Server-owned Team-to-watch map across the two Report submission routes and
prepared wait. Only a held read creates a Team entry. Publish only to an
existing sender. Prune entries with no receivers when registering and
remove a dormant entry encountered during publish. A global cap of 64
held requests is an initial experiment value, with no setting. Acquire a
permit without blocking, after checking the prepared scope, and release it
and the receiver on return or disconnect. When no permit is available,
return the normal short-read outcome and keep existing five-second
idle pacing for that caller. This keeps a busy Team's sleepers from
exhausting the connections or request slots needed for other commands.
The cap bounds the map even when total Team count grows. Test capacity
before selecting the value that ships.

### Hold a batch only when a sweep is idle

Use a bounded optional hold duration on the existing prepared
`ReadWaitReportBatch`. Ordinary and continuation visits remain short.
The CLI asks to hold only at the start of a new sweep after every target
has been visited and every page in the preceding sweep was drained.
Disable hold on the first sweep. Any report metadata, a continuation,
an ordered item error, or response truncation returns promptly for
normal CLI consumption. The server treats a wake as a hint and can
return a new empty batch early, so unrelated wakes coalesce and the
client continues to pace incomplete or unsupported holds.

Subscribe to the Team signal **before** the first read. Treat any
change since subscription as pending through that read and the decision
to sleep. A commit before subscription is seen in the initial snapshot.
A commit after that snapshot wakes a fresh read. Acknowledge an observed
wake **before** starting its next read, so an intervening commit can
leave one more wake pending. Cap a held request at 15 seconds, including
reads. Fresh snapshots at five-second intervals, including a final check
or the next immediate request at expiry, cover a lost signal. Hold
across these checks when all requested Tasks fit the batch. For more
than eight Tasks, only the first group of an idle sweep may hold, for
at most five seconds. A Team wake returns that group after a fresh read,
even if the Report is for a later group, so the CLI visits the remaining
groups immediately. The five-second check also returns control for the
later groups if a signal is lost or a commit occurs between sweeps.
Keep fair page order and the 1 MiB response bound. There is only one
request in flight per CLI invocation.

A normal held response has already paced the sweep. A short, empty
response caused by capacity fallback uses the existing CLI idle pacing.
Carry this distinction in the held-read response so the client cannot
double-sleep or spin under saturation. A resumed partial sweep never
adds a second hold. Bound the requested duration by remaining overall
and per-call time with room for the reply. Use immediate reads when
the remaining budget is too short. Reuse the existing overall monotonic
deadline and cancellation path. Do not stretch the regular unary
timeout for unrelated reads.

Every recheck obtains a new prepared-reader check and current
ledger read/authority snapshot. Reuse placement Event, Worker/Node
registration, current observation and per-Task report authorization.
Release DB transactions, pool resources and state mutexes before sleeping.
The existing HTTP admission guard remains scoped to the request.
Hold state contains only the receiver, validated reader identity and
request data. Revalidate reader lifetime before use after a wake.
If a binding, Team or authorization has changed, end with the existing
typed refusal. A seat or Node change without a Report wake is observed
at the next periodic check. Nothing is disclosed from a failed check.
Cancellation or closure does not synthesize a match. A stored qualifying
Report can satisfy the wait after Task closure or cancellation under the
existing read policy. A cancellation with no match can time out.

### Drain with the existing reader recovery path

Use the existing Server phase receiver in
[`WorkerTransport`](../../../apps/server/src/workers.rs#L172) and
[`quiesce_api`](../../../apps/server/src/lib.rs#L271). Prioritize phase
and request cancellation over sleep and the next check. On leaving
Ready, release a held request promptly with the usual retryable
unavailable response, without advancing positions. Drop any in-flight
read-only work before releasing the middleware's active request guard.
Keep the existing two-second drain budget and ordinary Worker
maintenance rules. Reject held admissions that race with quiescing.

Build on `8e11ef66` or its landed successor, including `4f3a86d1`.
Its wait path classifies a missing replacement Worker observation as
retryable unavailability and keeps a changed live observation as a
definitive binding refusal. Reuse that distinction both when a held
batch rechecks and when the same wait reader fetches its matching body.
The CLI renews a stale reader through the original pinned placement
and remaining invocation budget. Keep the complete per-Task cursor
state. A definitive or fresh credential refusal still ends the wait.
Extend `pending_result_wait_survives_worker_observation_gap_and_server_replacement`
in `apps/azami/tests/shared_entry_compat.rs` to cover a request already
held at quiescing and a cached reader used on the replacement. This
extends the existing recovery path without a second retry policy.

### Fetch exactly the matched Report using the prepared reader

The CLI remains the sole matcher. Consume visits in order and reports
in Event order. In default mode a Result matches even with a later
Progress on the same page. With `--progress`, the first unconsumed
Progress or Result in that order matches. `--after` suppresses consumed
Progress for the same caller and does not hide a Result. Commit
positions for consumed observations only. Do not change the matching or
pagination of other targets. `observed_progress` remains metadata.

After selection, use the same prepared reader for its existing
[`ReadTask`](../../../apps/server/src/workers/formation_entry.rs#L737)
operation with the matched Task, page size one, and a position
immediately before the matched sequence. Apply the page-size limit
before fetching bodies, reusing the
[`task read` body path](../../../packages/application/src/run_reads.rs#L527)
and its retention, authorization and observation checks. Verify the
returned Task ID, Report ID and sequence exactly before displaying any
text. No body is emitted on a newer snapshot's authority refusal.
A read-only renewal after an interruption retries this exact lookup
inside the original overall deadline. A disappeared or oversized body
does not turn a metadata match into a match on another Report.

Return one JSON result with the existing match fields and `body`
(text or null), with `body_read_command` when the body cannot fit.
Terminal output identifies the matched Report and prints its text using
the existing safely rendered report text. Use the same stored byte cap
(currently 64 KiB) and existing output envelope bounds. If the longer
text cannot fit the wait response, preserve the match and provide one
shell-quoted command of the form
`azami task read TASK_ID --team=TEAM_ID --page-size=1 --page-token=POSITION`
where POSITION is immediately before the matching sequence. Expired or
absent text is reported as unavailable. Do not say the follow-up can
restore expired text. Use the same behavior for Progress and Result.

This uses one conditional body RPC in the same invocation and is
estimated at nine SQL exchanges for a successful retained body on
PostgreSQL. The comparable external read currently uses two RPCs and
20 exchanges, including its own preparation. Packing bodies in each
batch would duplicate selection or fetch text for Reports the CLI
does not consume. Retain the simpler extra RPC until measurements show
it dominates.

## Risks / Trade-offs

- The estimate for a fully idle single-batch waiter is about four RPCs
  and 48–64 SQL exchanges per minute, depending on whether the expiry
  check and next request duplicate a read. The baseline is 12 and 48.
  A matching wake adds one authorized batch read. Compare against
  shortening to two seconds, which costs about 30 RPCs and 120
  exchanges per minute. No claim about CPU or tails before sampling.
- Team-level signaling may wake an unrelated wait within one Team.
  Coalesce; count wake-ups and rows scanned under active Report traffic
  before adding per-Task indexes or registrations.
- Budget about 180–230 handwritten product lines, excluding generated
  bindings and tests. Keep the existing body RPC, Team-local signal
  and ordinary polling fallback. If the diff grows materially past
  this range, remove any fast path for selecting/packing bodies or
  per-Task subscriptions first. If needed, compare a five-second held
  request with fewer internal checks before generalizing the scheduler.
- PostgreSQL LISTEN adds an owned connection and reconnect semantics
  for the same process that already knows its successful commit.
  Durable wakes and unconditional fast polling add I/O or startup
  state. Existing process-local commit and periodic Ledger reads
  cover the current single-Server deployment. No ADR is needed for
  this bounded use of existing authorization and shutdown boundaries.
