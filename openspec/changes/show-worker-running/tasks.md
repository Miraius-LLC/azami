# Tasks

Implementation was authorized. See [verification](verification.md) for executed
checks, captured screens, earlier fixture failures, and platform limits.

## 1. Lifecycle notifications

- [x] 1.1 Add typed, value-free lifecycle notification wiring to the actual persistent-receipt and non-Unix Worker entry points; verify deterministic connection tests cover initial wait, first subscription, loss, repeated attempts, restored subscription, and nonretryable failure without premature or duplicate notices; cover both first and replacement subscriptions followed by receipt-node or observation/catalog initialization failure.
- [x] 1.2 Keep only the stopping notice on the existing shutdown path and cancel pending presentation timers; verify no stopped-completion notice or post-shutdown connection notice is emitted, and verify shutdown during initial connection, outage backoff, and in-flight delivery draining, including a failed drain and an unconfirmed receipt. Preserve existing receipt, retry, and exit semantics, and document the observer contract beside its API.

## 2. Terminal presentation

- [x] 2.1 Add the English and Japanese copy from design.md through existing CLI catalogs and language selection; wire notices only for running Workers with terminal stdout and stderr and JSON off. Verify localized rendering, fixed text without sensitive values, and best-effort notice-write failures that leave Worker operation intact.
- [x] 2.2 Add isolated PTY and output-capture coverage for both languages, stdout-only redirection, stderr-only redirection, both redirected, stdin redirected with terminal outputs, and JSON on a terminal. Assert unchanged diagnostic fields, sampling, destination and English codes, unchanged JSON completion/failure output, no notices for enrollment commands, and no per-heartbeat or per-attempt human spam.
- [x] 2.3 Update the running-Worker section of docs/getting-started.md with keep-open, retry, and Ctrl+C guidance; verify the examples match the catalog and preserve pairing/join and build-identity ownership without advertising automatic service installation.

- [x] 2.4 Test the two-second stability debounce with a controlled clock: the three-cycle English/Japanese example, continuous flapping, final disconnected and final connected outcomes without further events, loss exactly at timer expiry, shutdown/failure with pending recovery, and initial failure followed by first success. Assert one-time guidance, bounded human lines, latest-generation output, and unchanged diagnostic events and reconnect timing. These are functional timer tests, not performance trials.

## 3. Integration verification

- [x] 3.1 Run the focused connection and CLI tests, `mise exec -- .config/openspec-ci validate --all --strict`, `git diff --check`, and `mise run check`; record actual outcomes and skips, and confirm the final diff changes no protocol, stored data, enrollment presentation, or startup diagnostic contract.

## Workflow follow-up

- Archive the foundational `connect-workers-to-server` capability before this additive delta, or reconcile archive ordering explicitly before archiving.

- [x] Correct optional-output backpressure: demonstrate the stalled-writer failure
  before the fix, use a cancellable nonblocking terminal adapter and latest-only
  pending state, bound stopping-notice waiting, and test a full disposable PTY
  without changing the original descriptor flags. Record existing blocking
  diagnostic paths separately; do not claim an eight-agent performance trial.
