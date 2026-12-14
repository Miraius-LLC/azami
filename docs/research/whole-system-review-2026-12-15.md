# Whole-system review, 2026-12-15

This record consolidates eight independent investigations into one
decision list. Each finding is classified once: **Do** (ordered, to be
turned into TODO goals after maintainer review), **Not now** (with the
trigger that reopens it), or **Rejected** (with the reason, so it is not
investigated again). Finding IDs refer to the source documents below.

| Topic | Source documents |
| --- | --- |
| Boundary audit and refactoring | [boundary-audit-a](boundary-audit-a.md) (BA-A*), [boundary-audit-b](boundary-audit-b.md) (BA-B*) |
| Bugs | [bug-survey-a](bug-survey-a.md) (BUG-A*), [bug-survey-b](bug-survey-b.md) (BUG-B*) |
| Latency | [latency-survey-a](latency-survey-a.md) (LAT-A*), [latency-survey-b](latency-survey-b.md) (LAT-B*) |
| CI and test speed | [ci-and-test-speed-a](ci-and-test-speed-a.md) (CI-A*), [ci-and-test-speed-b](ci-and-test-speed-b.md) (CI-B*) |

## Overall picture

- **No dependency-direction violation.** Both boundary audits found the
  declared crate graph intact. Structural findings are duplication and
  large files, not forbidden edges.
- **The most serious problems are about identity and evidence.** Both bug
  surveys independently found that enrolling a Worker again replaces the
  machine's Node credential and strands its seats. This happened in daily
  use on 2026-12-14. Several findings share one theme: a Task can stay
  open or silent without the user being told why.
- **Latency has one high-impact observed event, but no proven cause.** A
  19.984 s ledger COMMIT preceded a server drain. Both latency surveys
  recommend attribution with existing diagnostics on recurrence, not a
  speculative change.
- **CI time is dominated by Rust builds inside one job.** Both CI audits
  recommend a measured baseline before any tuning, and keep coverage
  unchanged.

## Do, in order

The order puts correctness and data-safety problems first, then problems
that leave users without a next step, then measurement work. Items that
touch the same code are grouped so one change closes them together.

| # | Goal | Findings | Why this position |
| --- | --- | --- | --- |
| 1 | Enrolling again does not silently replace a working Node. `worker join` on a machine with an enrolled Worker stops and asks, offers to close or move its seats, and the managed Worker restarts cleanly under a new Node. Enrollment reports success and failure clearly, including an empty token. | BUG-A1, BUG-B1, BUG-B2, BUG-A7, BUG-B8 | Observed in daily use; stranded all seats on one machine. Two surveys agree. |
| 2 | A `task list` continuation cursor is bound to the seat it came from, so a cursor cannot skip another seat's notices. | BA-B1 | Possible silent loss of notices. Small and focused. |
| 3 | A Task that has a Result but no Receipt can be closed through an existing recovery path, and `task close` shows the unresolved Delivery ID and the next command instead of syntax help. Receipt intake failures are distinguishable in diagnostics. | BUG-A5, BUG-B3 (diagnostics), BUG-B4 | Observed tonight on machines without receipt hooks. Keeps the input fence. |
| 4 | A withheld delivery always records why. A native route timeout records a deferral reason, and a transient foreground change does not permanently block safe recovery. | BUG-A2, BUG-B7 (visibility), BUG-A4 | Tasks stayed silent with no reason in existing output. |
| 5 | Worker cutover is not blocked by reservations of already closed Tasks. | BUG-A3 | Blocks the self-update path that just landed. |
| 6 | `task wait` does not reread consumed history pages and keeps its idle backoff. | BUG-B5 | Adds load and delay on long Teams. Small. |
| 7 | Wording and small guidance fixes: Operator rejection points to the seat-discovery path; remaining Run, Assignment, Assignee and `inbox` wording in live help, locales and docs; a historical literal `coordinator` Member ID keeps `member show` working for its owner; coordinator docs explain how `task read` and an idle `task wait` observe Reports differently. | BA-A1, BA-A6, BA-B2, BUG-A6, LAT-B Do | All small, user-facing, and in current text. Frozen stored and wire names stay. |
| 8 | A CI baseline from existing runs: checkout SHA, queue and start, per-step wall time, build markers, cache transfer and counters, with local queue time kept apart from check time. Recorded as an experiment before any tuning. | CI-A1, CI-A2, CI-B1, CI-B2, CI-B3, CI-B Do | Needed before any CI change can be judged. Read-only. |
| 9 | Run the already drafted slow-test trials (build identity fixture, skills staging scratch on RAM-backed storage) under the experiment contract, in the shared heavy-check queue. | CI-A5 | Pre-registration drafts exist; adoption thresholds are fixed in advance. |

## Not now

Each item is documented here and stays out of TODO until its trigger
occurs.

| Finding | Reason | Trigger to reopen |
| --- | --- | --- |
| Server write stall and reader-lease expiry (LAT-A1, LAT-B1) | Cause unproven; existing renewal-stage diagnostics now landed. | The stall recurs. Then attribute with the existing logs and register a matched workload trial. |
| Native Codex delivery stage timing (LAT-A2) | Owned by its existing pre-registration. | Its disposable fixture is available. |
| Pane observation freshness and recovery pacing (LAT-A3, LAT-B4) | No measured contribution yet. | Repeated delay after the destination is current and eligible. |
| Report polling and history replay cost (LAT-A4, LAT-B3), task list cancellation summary cost (BA-B3), candidate scan replay (BUG-A9) | Plausible scaling cost, no load measurement. | Sustained commit-to-read gap on large Teams, recovery or cutover missing its expected time, or material ledger growth. |
| CLI first-output setup (LAT-A5, LAT-B5) | Low in historical fixtures. | Current measurement shows local preparation matters for a routine command. |
| Duplicated seat selection and output across entry points (BA-A2) | Maintenance risk, no defect. | The next change that must update several context readers together. |
| Recovery state strings across three layers (BA-A3) | No current mismatch. | A recovery state is added or counts diverge. |
| Seating retry subformat in two endpoints (BA-A4) | No current disagreement. | Before the next seating intent version. |
| Large ledger, Worker and smoke-test files (BA-A5, BA-B6) | Size alone shows no bug; splitting fences risks replay guarantees. | A behavior change in one owning path with a demonstrated regression burden. |
| Storage and wire types on public Rust surfaces (BA-A7, BA-B4, BA-B5) | Allowed by the dependency rules. | A consumer needs a stable Rust facade, or a second storage adapter. |
| Message identity and shell rendering rules (BA-B7) | Behaviors differ by design. | A notice identity, quoting or command-guide change. |
| Pairing consumed before the credential is saved (BUG-A8) | Frequency unknown; clearer guidance may suffice. | A reproducible lost-response incident without usable recovery. |
| Oversized offer across versions (BUG-B6) | Check the published-version matrix first. | An unexplained oversized offer in a supported pairing, or after a coordinated upgrade. |
| Automatic Receipt recovery and seat continuity across a new conversation (BUG-B3, BUG-B7) | Needs evidence that separates failed intake, observation and a real session change. Seat continuity is a known goal, deliberately scheduled after current work. | A sanitized trace or isolated fixture; or the seat-continuity work starts. |
| Skip the Rust job for record-only batches (CI-A3) | Safe subset and required-check behavior unproven. | Recent batches are classified against the allowlist and the remaining gates are listed. |
| Split or shard the Rust job, separate PostgreSQL (CI-A4, CI-B4) | Would repeat setup and builds; no matched gain elsewhere. | Stage timings show a large independent block after charging duplicated setup. |
| Cache archive size and key policy (CI-B2) | Net effect unmeasured. | Repeated misses or evictions with measured net wall time. |
| Local queue versus active check reporting (CI-B5) | Needs an approved current sample. | The baseline in Do 8 or an approved local sample. |

## Rejected

| Proposal | Reason |
| --- | --- |
| Rename frozen Run and Assignment identifiers, event payloads or protocol names | Breaks stored and wire contracts for no visible gain. Visible wording is fixed in Do 7 instead. |
| Rewrite dependencies wholesale | No forbidden edge exists. |
| Merge the CLI and Worker quoting functions (BA-A8) | The two callers have different output contracts. |
| Resend when a Receipt or RPC response is missing, or treat an expired input lease or timeout as proof of non-input | Allows duplicate turns. The domain fences input by generation and binding and has an explicit abandonment transition. |
| Accept a historical Node or pane identity as current authority | Defeats the binding checks that protect seats. |
| Treat expired Report bodies as data loss | Thirty-day body expiry with retained metadata is documented policy. |
| Add a new command for each symptom | Existing read and failure surfaces can carry the information; the command surface stays small. |
| Shorter heartbeat or faster universal polling | Adds load without proving a smaller end-to-end wait; heartbeat does not schedule pane snapshots. |
| Relax reader, binding or commit fences for speed | Changes correctness; not a like-for-like latency comparison. |
| Switch database backend based on the forwarded-route comparison | Targets an unproven cause. |
| Reopen shared-key or restricted-save sccache policy, cross-worktree sccache sharing, linker thread limits, workspace-wide test optimization level | Already tried here or in other repositories with unsuccessful or inconclusive results. |
| Drop integration tests, doctests, PostgreSQL coverage, ignored-test checks or workflow validation to save time | Changes the workload instead of speeding up the check. |
| Split the docs job off again | Already off the critical path. |
| Change local or CI parallelism | Parallelism is managed outside this repository. |

## Where results live

| Kind | Location |
| --- | --- |
| Investigations, including this review | `docs/research/` |
| Measured trials (Do 8 and 9) | `docs/experiments/`, pre-registered, with the generated index |
| Verification and review records | `docs/reviews/` |
| Designs for Do 1–7 | `openspec/changes/` and `docs/adr/` |
| Goals and close conditions | `TODO.md`, after maintainer review of this list |

## Verification

Read the eight source documents at their merged commits and classified
every finding they list. No code, test, benchmark or service operation
was run for this review.
