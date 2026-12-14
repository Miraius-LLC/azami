## Context

The connection task polls Delivery, heartbeat, shutdown, and Receipts together.
Its reconnect logger and direct stderr writes in delivery, observation, and
Receipt code can block that task. On macOS, the managed log drain already
decouples rotating file writes, but the Worker still writes into a blocking
pipe. Linux managed stderr goes to the journal.

## Goals / Non-Goals

Protect operational progress from diagnostic writes using one queue per
Worker invocation. Keep existing startup validation, foreground notices,
managed destinations and retention, and Receipt persistence in their
owning paths. This change covers diagnostic I/O from entry into the
operational loop through the final success or failure report.

## Decisions

### Put a bounded queue before stderr

The executable owns the queue lifetime around Worker operation and supplies
an internal producer to Worker code, including the observation and Receipt
paths. Serialize each existing diagnostic into one owned record at the
emission point, including its existing timestamp. Use one dedicated standard
thread to write records to the existing destinations. Route the final
operational failure report to stderr and the successful JSON result to stdout
through that writer as well. Bypass the generic synchronous result printing
for this Worker invocation once it enters the operational loop. A shared
stdout/stderr pipe can block either write. The process exit code is computed
from the operational outcome independently of both writes.

Protect the FIFO with a short in-memory lock. The consumer removes a record
and releases the lock before taking the stderr lock or doing I/O. The
producer never waits for space or calls the sink, and neither side holds the
queue lock during formatting, sink operations, or shutdown waits. One
writer preserves FIFO order across the Worker diagnostics. Foreground notices
retain their own writer and may interleave as before. A Tokio blocking task
alone would still let a stalled writer delay runtime teardown. Changing
the process stderr flags would affect other writers and would not cover
regular file stalls.

### Retain useful complete records

Cap the diagnostic queue at 128 records and 128 KiB. Allow one additional
bounded in-flight record. Drop an oversized record whole. Retry attempts
and repeated deferral or rejection details are routine. Connection loss and
recovery, Receipt persistence failures, and unconfirmed Receipt warnings
are priority. Among priority records, connection loss, Receipt persistence
failures, and unconfirmed Receipt warnings are causal records.

Protect the oldest queued causal record from eviction until the writer takes
it. A causal record already in flight stays outside eviction as well.
Routine arrivals are dropped when full. Priority arrivals evict the oldest
routine records first, then the oldest unprotected priority records until
they fit. If only protected or in-flight evidence remains and the arrival
cannot fit, drop the arrival. Append retained arrivals in FIFO order.
Once a causal record has been taken, the next oldest queued causal record
receives protection. This preserves the first still-unwritten cause across
a sequence of retries and recovery messages.

Reserve one slot of at most 16 KiB for the final result or failure report,
separate from the ordinary queue limits. This makes terminal output immune
to queue pressure, without jumping ahead of retained diagnostics. Preserve
the existing output for normal reports. If an exceptional failure would
exceed the slot, render a compact report in the same output mode with the
same error code and exit status and a fixed omission message in place of
oversized detail. Never truncate a JSON record mid-document.

Count drops separately for routine and priority records. A best-effort
single-line JSON diagnostic, `worker_diagnostics_omitted`, carries numeric
`count`, `routine_count`, and `priority_count` fields, all saturating.
Emit it before the next retained record after a loss, or on an idle drain
or shutdown if possible. Exclude record contents. Stop writing to a
destination after its first unrecoverable error and discard subsequent
records for it. Writer setup failure also degrades to discarding. No
synchronous fallback is needed. Downstream sinks may still lose bytes during
partial I/O or managed log overflow.

### Share the exit budget

Capture one absolute deadline at the instant the operational transport
future returns, after its existing Delivery and Receipt cleanup. The
foreground notice wrapper receives this deadline before handling its
pending stopping notice. Keep its existing short cap, limited further to
the remaining shared time. Final result enqueue, writer completion, and
managed log draining all use the same deadline, 500 ms after transport
completion. If transport never started, existing startup error handling
and log teardown still apply.

Close producer admission after offering the final record. Wait for writer
completion only within the shared deadline. Once it finishes, the macOS
log guard can close its pipe writers as usual and drain for the remaining
time. Its operational Drop path must never create a second deadline. If
a writer is still active at expiry, skip redirection and log waits and let
process exit release descriptors. Never join a blocked writer. Exit with
the existing success or operational failure code even if neither final
stream can accept bytes.

## Risks / Trade-offs

A permanently blocked sink can lose even priority diagnostics. The bounded
in-memory queue and best-effort omission notice prevent an output problem
from becoming a transport problem. Managed startup file setup and durable
Receipt writes can still experience their own storage delays.

## Migration Plan

Use the existing executable upgrade and rollback paths. The default
behavior applies on the next Worker start with the new binary and requires
no changes to service registration or configuration.
