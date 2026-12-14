+++
date = "2026-12-14"
topic = "worker"
trial_kind = "diagnosis"
title = "Diagnose stderr pipe backpressure"
status = "On hold"
experiment = "Compare a disposable Rust child with an undrained full pipe, after draining it, and with /dev/null."
result = "The child did not exit within 500 ms behind the full pipe and exited after draining; no full Worker latency sample."
reason = "The mechanism was observed in a small probe. It gives no production frequency or measured effect of the shipped change."
revisit_when = "Repeat with a pinned Worker, a synthetic saturated sink and matching A/A and A/B conditions to measure transport impact."
anchor = "preregistration"
+++

# Worker diagnostics and transport progress

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review found nonblocking Worker diagnostics necessary. They were subsequently implemented.

## Preregistration

This disposable mechanism probe had no recorded preregistration. The target
was the locked stderr write in `apps/worker/src/connection.rs:288–307`.

## Conditions

The source baseline was `fc1c309`; the candidate was a synthetic Rust child,
not a separate Worker revision. The probe ran on macOS. CPU, load and binary
digest were not recorded. Machine dependence is undetermined. Raw fixture
output and its SHA-256 were not recorded in the supplied investigation.

## Results

## Observed at fc1c309

- **Delivery and heartbeat.** A native route rejection writes to stderr before
  awaiting the deferral RPC (apps/worker/src/delivery.rs:950–959). The
  Delivery future and the stop future that polls heartbeat, observations and
  Receipts share a task (apps/worker/src/connection.rs:477–492, 541–561,
  1033–1043). A synchronous write inside that task prevents the other
  branches from being polled, even on a multi-thread runtime.
  [Tokio select runtime behavior](https://docs.rs/tokio/latest/tokio/macro.select.html#runtime-characteristics).
- **Reconnect and shutdown.** The JSON connection logger locks stderr and
  writes synchronously (apps/worker/src/connection.rs:288–307). Loss logs
  precede backoff, retry logs precede the next attempt, and recovery logs
  precede serving the new subscription (390–412, 418–426, 446–461).
  Shutdown is polled on this path too. The unconfirmed Receipt warning can
  delay return even after the transport loop finishes (268–274, 637–639).
  Other direct writes include observation and Receipt errors. Ignoring a
  write error does not bound the write; Rust's eprintln! can panic on a
  stderr write error. [Rust eprintln!](https://doc.rust-lang.org/std/macro.eprintln.html).
- **Disposable probe on macOS.** Prefilled an anonymous pipe in nonblocking
  mode to 65,536 bytes, restored blocking mode, then ran a tiny Rust child
  with that pipe as stderr. It prints markers around the same locked
  writeln! used by the connection logger. With the reader open and idle,
  the child did not exit within 500 ms. Draining the prefill let it emit the
  second marker and exit 0. Both markers and exit 0 also appeared in the
  /dev/null control. The child had a cleanup deadline and the temporary
  source and binary were removed. This isolates the write mechanism.
  Worker integration, PTY stalls, disk stalls, and workspace tests were not
  run. [Pipe backpressure reference](https://man7.org/linux/man-pages/man7/pipe.7.html).
- **Current sinks.** Manual start inherits stderr, so a terminal, pipe
  reader, file write, or another stderr lock holder can delay diagnostics.
  The optional terminal notices have their own cancellable path
  (apps/azami/src/worker_notices.rs:30–38, 84–104). macOS managed start
  sends early stderr to startup.log, then redirects to blocking pipes
  drained by separate threads. Each disk writer has a 32-chunk queue,
  drops bytes on overflow with a best-effort marker, discards after a disk
  error, and has a shared 500 ms shutdown drain budget
  (apps/azami/src/worker_service/logging.rs:13–15, 109–169, 171–244).
  Steady-state disk stalls are already isolated while the pipe drain runs.
  Pipe saturation and stderr lock contention remain possible. Linux managed
  start uses the journal (apps/azami/src/worker_service/systemd.rs:191, 382–397).

## Expected impact and options

- Frequency is unknown. Normal draining output may never expose this.
  Paused terminals, stalled capture readers, delivery deferrals and flapping
  connections are plausible trouble spots. Connection retry logs already
  occur only on power-of-two attempts after loss. With today's behavior,
  one record can delay delivery, cause missed heartbeats, postpone recovery
  or leave shutdown waiting until output resumes.
- Overflow candidates are repeated retry/deferral records and then whole
  diagnostic records with a count of omissions on recovery. Keeping recent
  state transitions, the first actionable error and the unconfirmed Receipt
  warning has more diagnostic value. Any retained warning is best effort
  during permanent blockage. Preserve existing record format and ordering
  under normal load. Delivery actions, Receipt persistence and protocol
  acknowledgments must stay independent of log loss (connection.rs:773–805).
- Small code options include a bounded try-send queue of complete records
  to one dedicated writer, or a lossy nonblocking writer library with the
  existing format. Compare coverage of direct stderr calls, bounded bytes,
  write failures and exit behavior. A blocking writer still needs a finite
  exit wait, and Tokio spawn_blocking alone can hold runtime shutdown.
  Extending the managed pipe drain would reuse code but retain the ingress
  pipe and stderr lock. [tracing-appender](https://docs.rs/tracing-appender/latest/tracing_appender/non_blocking/index.html).
  [Tokio blocking task shutdown](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html).
- Documentation and existing commands can steer manual users away from
  undrained pipes and toward a draining consumer or a private local file.
  File redirection needs retention and still allows disk stalls. Managed
  users can use worker status and its log commands (docs/worker-service.md).
  These options reduce exposure without adding a command, but do not bound
  foreground writes and require action from users when their sink stalls.

## Decision

On hold as a performance comparison. Diagnostic isolation was implemented
separately. No paired counts, A/A spread or A/B latency were measured.

## Revisit conditions

Repeat with a pinned Worker, a synthetic saturated sink and matching A/A and A/B conditions to measure transport impact.
