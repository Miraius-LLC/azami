# Tasks

## 1. Bound command recovery

- [ ] 1.1 Share one command deadline across CLI entry, client connection, Member preparation, execution, and reconciliation. Retain existing deadlines, task wait cursors, backoff, and phase-specific failures.
- [ ] 1.2 Add recognized pre-execution recovery signals on the authenticated Worker path. Test the gap before handshake, drain refusal, missing projection for the verified seat, and a restart between preparation and execution. Pin the original actor and placement. Test immediate failure for invalid or unknown credentials, changed session or placement, denied role, and unrecognized 503/error text.
- [ ] 1.3 Resolve an uncertain write by original Command ID and immutable intent under the original authority. Test a lost reply after COMMIT, an inconclusive lookup while the first request may still execute, and confirmed no execution. Verify that matching outcomes preserve the original result and incompatible intent remains a conflict.
- [ ] 1.4 Verify end-to-end deadline expiry, cancellation, and one localized interactive stderr notice after one second. Keep short waits silent and preserve noninteractive/JSON output.

## 2. Commit activation with its first Event

- [ ] 2.1 Move activation from reader registration, renewal, and retirement to the fenced append of the selected gated Event pair. Audit optional codecs and every gated append path. Preserve the existing transaction and lease checks, Event bytes, and already active pairs.
- [ ] 2.2 On SQLite and disposable PostgreSQL, exercise both orders of reader admission versus first append, expiry and retirement, rejected input, unused fallback, rolled-back batch, and a lost COMMIT acknowledgement. Verify prior-reader admission after candidate startup and shared-format writes, and refusal after the first incompatible Event commits.

## 3. Verify the replacement

- [ ] 3.1 Preregister and repeat the active-work experiment with independent disposable PostgreSQL 19/SCRAM Ledgers. Run at least five same-build and five approved old-to-new swaps on each of local HTTP and remote verified HTTPS. Require zero failed commands, missed or duplicate effects, and manual recovery. Capture command/Worker interruption and hook convergence times.
- [ ] 3.2 Exercise the loss-after-COMMIT, held hook, pending Result, and preparation-restart boundaries. Record negative tests and unobserved boundaries separately. Document the verified fallback and operational limits, then run strict OpenSpec validation and the workspace check.
