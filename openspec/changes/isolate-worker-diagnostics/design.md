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
operational loop through the final failure report.

## Decisions

### Put a bounded queue before stderr

The executable owns the queue lifetime around Worker operation and supplies
an internal producer to Worker code, including the observation and Receipt
paths. Serialize each existing diagnostic into one owned record at the
emission point, including its existing timestamp. Send the existing final
operational error rendering through the queue as well. This avoids a
synchronous stderr fallback after transport returns. Use one dedicated
standard thread to write records to the existing destination. Only that
thread touches stderr for these diagnostics.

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

Cap pending records at 128 and 128 KiB with at most one additional bounded
record in flight. Drop a record exceeding the byte budget as a whole.
Retry attempts and repeated deferral or rejection details are routine.
Connection loss and recovery, Receipt rejection due to persistence failure,
unconfirmed Receipt warnings, and the terminal failure report are priority.
When full, drop an incoming routine record. For a priority record, evict
the oldest waiting routine records first and then the oldest waiting
priority records until it fits. Append to the tail after eviction. An
in-flight write is outside eviction. These are internal defaults.

Keep a saturating omission count separate from the queue. Emit a
single-line JSON diagnostic with a fixed event name
`worker_diagnostics_omitted` and numeric `count` before the next retained
record after a loss, or on an idle drain or shutdown if possible. Include
no record contents. Stop attempting writes after an unrecoverable sink
error, clear pending records, and discard later ones. Writer setup failure
also degrades to discarding. Avoid reporting either failure synchronously
to stderr. Downstream sinks can still lose bytes during partial I/O or
existing managed log overflow. Receipt persistence and delivery state
remain the source of truth.

### Share the exit budget

After existing transport cleanup and final failure enqueue, close producer
admission and wait for a completion notification for at most 500 ms, using
a single absolute deadline for the diagnostic thread and the macOS managed
log drain. Once the diagnostic writer finishes, managed shutdown closes
its pipe writers as usual and drains for the remaining budget. If the
diagnostic writer is still blocked at the deadline, skip redirection and
drain waits and let process exit release its descriptors. Never join a
blocked writer. Preserve the exit code independently of output.

## Risks / Trade-offs

A permanently blocked sink can lose even priority diagnostics. The bounded
in-memory queue and best-effort omission notice prevent an output problem
from becoming a transport problem. Managed startup file setup and durable
Receipt writes can still experience their own storage delays.

## Migration Plan

Use the existing executable upgrade and rollback paths. The default
behavior applies on the next Worker start with the new binary and requires
no changes to service registration or configuration.
