# Tasks

## 1. Define the command and first-match output

- [x] 1.1 Add task wait with explicit targets, --run/--as-member and
  positive --timeout seconds defaulting to 300. Verify missing arguments,
  overflow and duplicate targets; document the command and cancellation
  limitation without implicit actor selection.
- [x] 1.2 Return the matched Task, reporting Member and Report IDs,
  plus remaining IDs as unconfirmed. Test one JSON object, localized text,
  expired bodies, explicit kind, observed_progress, next_cursor and no body/intermediate JSON output; document task reports for bodies.

- [x] 1.3 Add --progress/--after validation, scoped resumable cursors and text progress notices; test old-progress suppression, malformed/wrong-actor cursors and no completion claim.

## 2. Compose fair, bounded, authorized reads

- [x] 2.1 Use existing Report reads and opaque page tokens; return at the
  first Result without waiting for other targets or pages. Test existing
  and later-page Results, default progress exclusion, optional progress wake-up, per-Task cursors, between-invocation arrivals, unread-page preservation, fair access when another
  target has a large history, and typed read/auth failures. Document that
  remaining IDs are unconfirmed, not a complete status inventory.
- [x] 2.2 Pin origin, Run, Member, pane and session through existing
  preparation and renewal. Test replacement and rejected credentials stop
  without Operator fallback, and no close, cancel or other mutation occurs.
- [x] 2.3 Bound preparation, reads, retries and spaced unsuccessful polls
  by one monotonic deadline while retaining unary budgets. Test timeout
  and Ctrl-C with a deterministic clock. Document the simple no-Result
  timeout and shell-quoted repeat command without per-target diagnostics.

## 3. Verify the composed workflow

- [x] 3.1 Exercise two Tasks: return on the first observed Result
  without waiting for the other, read its body with task reports, and
  repeat wait for the unconfirmed target. Verify repeated invocations can
  observe stored Results and progress alone never satisfies default wait; --progress is explicitly not completion.
- [x] 3.2 Run relevant CLI/executable checks, strict OpenSpec validation and
  the workspace check before pushing; report actual results and skips.
  Review the diff for unintended protocol, storage or credential changes.

## Workflow follow-up

- Integrate into develop only with or after rename-assignment-to-task;
  that change owns the underlying rename.
- Before archive, ensure expose-formation-cli establishes the formation-cli
  base and reconcile archive order with organize-cli-by-noun. Keep
  discover-member-identity's omitted-actor behavior outside this change.

## Verification evidence

- `mise run check`: exit 0; 587 nextest cases passed, 31 skipped; doc tests passed.
- Focused CLI state/argument cases and executable deadline/interruption cases passed.
- SQLite Member/Report fixture passed with Result/progress wait, unchanged Ledger,
  timeout and changed-session rejection. The final fixture revision was rerun
  after the workspace check and passed; its existing PostgreSQL variant was
  skipped because no disposable PostgreSQL service was supplied.
- Focused Clippy passed. OpenSpec strict: 38 passed; diff whitespace check passed.
- No live deployment, user configuration, or external Herdr session was changed.
  No new ignored test was added. PostgreSQL, cross-platform and live Ctrl-C
  delivery were not exercised; interruption was tested via an injected signal
  future. Integration into develop remains coupled to the Task cutover.

## Review follow-up: bounded recovery and idle cost

- Reuse a negotiated report channel and its credential; retain local binding
  verification before reads. Reprepare through the pinned binding on transport
  failure or one stale-token rejection. Definitive preparation, fresh-token,
  Run and binding rejections still stop.
- Preparation and read failures use deadline-bounded backoff. Idle polling
  reaches a five-second sweep; active pages reset it. Existing wire APIs only.
- Paused-clock regression cases cover transient preparation and read failures,
  simulated server replacement and stale-token renewal, definitive rejection,
  original-deadline expiry and interruption. The empty eight-target/five-minute
  model makes 481 report reads plus four setup RPCs = 485 server calls, compared
  with 1,200 polls times five RPCs = 6,000 calls in the previous-loop model.
  These are deterministic call-count tests, not elapsed-time benchmarks.
  Local Herdr checks are separate from the server RPC count.
- A loopback RPC fixture verifies one handshake across repeated report reads
  and preserves typed Run rejection. Help explains --progress/--after and
  visible Results; the guide extracts failure cursors from `.next_cursor` on
  stderr. Repeat guidance uses --after only with --progress.
- Final follow-up verification: `mise run check` exit 0; 594 nextest cases
  passed, 31 skipped; doc tests passed. Strict OpenSpec: 38 passed, zero
  failures. Focused executable timing/recovery cases (8), CLI wait cases (6),
  and the negotiated-reader RPC case passed. Diff whitespace check passed.
- PostgreSQL, other operating systems, live Ctrl-C delivery, and replacement
  of a deployed server were not run. Replacement recovery was simulated in
  deterministic tests; loopback fixtures used disposable test services only.
  No commit, push (including dry-run), or user configuration change was made.
