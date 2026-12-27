# Tasks

Implementation follows the reviewed design. Checkboxes track full acceptance, not just code completion. Provider trials use disposable sessions and private configuration; never alter an existing user's services or settings.

## 1. Verify native attention behavior before implementation claims

- [ ] 1.1 Preregister a disposable acceptance matrix for supported Codex and Claude Code versions, platform, native route, hook configuration, and session state: idle, active turn/tool call, waiting for a question answer, and waiting for tool permission; deliver the trial plan in the owning Formation/Worker experiment record with its generated index entry before any timing trial.
- [ ] 1.2 In each state, submit one framed, clearly scoped synthetic cancellation notice through the existing native route to the verified disposable session. Record submission, actual visible/agent-consumed text, hook Receipt, whether human input was needed, and whether prior work continued. Use a bounded observation period declared in the plan; preserve timeouts, blocked and unmeasurable cases, provider versions, sample counts and output evidence. Never approve prompts or interrupt tools to count a pass; update the experiment record and generated index with all outcomes.
- [ ] 1.3 Compare the observed matrix with the reported question-wait incident. Deliver a reviewed support/limitation statement distinguishing queue acceptance from agent attention and tool cessation. If the native path cannot expose notices in a required waiting state, return that finding for design review before implementation; do not add an interrupt or host fallback implicitly.

## 2. Domain and storage contract

- [ ] 2.1 Add explicit Delivery purpose and purpose-aware eligibility while retaining closed-work rejection. Verify domain tests for cancellation notices, ordinary work, fabricated causation, wrong Task generation, wrong recipient/binding, absent destination and inactive Run; update ADR 0004 with the purpose distinction and end behavior.
- [ ] 2.2 Atomically record cancellation plus one notice registration under the existing authorized command transaction. Verify matching retries, conflicting retries, injected commit failure, and both orderings against Report, original input admission, seating and Run end; document the transaction's authority and failure classifications.
- [ ] 2.3 Add versioned persisted notice facts and any deferral kind, retaining historical event meanings and reader gating. If a migration is needed, declare its policy in `packages/storage/src/compatibility.rs`. Verify SQLite and disposable PostgreSQL replay/upgrade tests, reader incompatibility with no partial cancellation, legacy cancellation without backfill, and command retry identity; document supported rollout and downgrade limits.

- [ ] 2.4 Extend seating's unresolved-input check outside `open_tasks_for` to captured recipients of cancellation notices. Verify domain and transactional tests on SQLite and disposable PostgreSQL with zero open Tasks: admission first rejects each of vacate/reseat/transfer; seating first invalidates both reserved and unreserved notice admission, including same-session reseating and a later return. Cover a stale seating preview, whole-plan atomic rejection, unrelated Member success, and resolution by matching evidence/explicit abandonment (not expiry alone); document the recipient-scoped fence and durable seating invalidation.

## 3. Protocol, dispatch and Worker

- [x] 3.1 Add purpose/context and Worker capability negotiation without interpreting unknown purpose as work. Regenerate bindings with `cargo run --locked -p azami-protocol --example regenerate` and pass the generated-binding test; test old Worker deferral and old work traffic. Document the wire compatibility contract alongside the source.
- [ ] 3.2 Route cancellation notices through existing post-commit scheduling, reservation, binding and admission. Verify server tests for Worker reconnect/server replacement, same-ID recovery, changed session, no destination, Run end before admission, and late Receipt after end; assert no recovery resubmits uncertain input.
- [ ] 3.3 Render cancellation-specific guidance in English and Japanese with verbatim reason, correct Run/Member/Task and inbox command, no result-report instruction, and original frame. Verify Worker tests for framing, control characters, oversized reasons, native route priority, one adapter attempt, missing Receipt and no interrupt/approval/unguarded typing; document the new envelope and limitations.
- [ ] 3.4 Verify notice input uses existing leases, unresolved-input fences, explicit abandonment and hook durability. Test lost responses, repeated hook evidence, mismatched token/session, reseating, cancellation already committed and Run end blocked by notice uncertainty; preserve original work Receipt records in assertions.

- [ ] 3.5 Add storage-backed discovery and a conditional first reservation for committed, never-reserved cancellation notices, including registrations before a previous scan cursor. On SQLite and disposable PostgreSQL, inject server termination immediately after cancellation/notice commit and before first reservation, restart with the same ledger, reconnect the Worker and verify original IDs, one initial reservation, and eventual eligible offer without another cancel. Also terminate immediately after first reservation commit but before stream dispatch and verify fenced reoffer instead of a second initial reservation. Race repeated scans against normal dispatch; test transient capacity and all exclusion conditions (prior reservation, hook binding, admission, Receipt, deferral, abandonment, ended Run, changed/withdrawn recipient). Assert no stream dispatch before reservation commit and no automatic repeat of uncertain input; document both durability boundaries and scan cursor/retry behavior.

## 4. Existing CLI reads and guidance

- [ ] 4.1 Expose Message/Delivery identity in cancel results and purpose-specific evidence in inbox/status, retaining visibility rules and pagination. Verify CLI JSON and English/Japanese tests for committed-but-unseen cancellation, deferred notices, separate old/new Receipts, cursor after cancellation and unauthorized readers; update CLI documentation/help with available commands only.
- [ ] 4.2 Keep `task_already_closed` classification, retry safety and exit code while adding inbox recovery using the selected Run/Member. Verify canceled and normally closed Tasks, shell-safe command rendering, and no credential switching; update Member guidance so obsolete questions and Reports are not requested.

## 5. End-to-end acceptance and review

- [ ] 5.1 Repeat the disposable provider matrix through actual `task cancel` after implementation, including a replacement Task and a reused pane. Verify one cancellation notice, correct conversation, distinct Receipt evidence and no forced tool stop; update experiment records/index and publish limitations for all failed or unmeasurable states before release.
- [x] 5.2 Run `mise exec -- .config/openspec-ci validate --all --strict`, focused regressions and `mise run check`; report actual passes/failures/skips and separate SQLite/PostgreSQL results. Review current documentation, frozen history compatibility and generated bindings with the implementation diff.

## Workflow follow-up

- Independent design review was accepted before implementation. The coordinator authorized code and fixture work before real-provider acceptance; do not archive with that acceptance incomplete.
- Before archive, consolidate the dependent baseline changes (`cancel-formation-assignments` and `add-message-delivery`) so MODIFIED requirement targets exist; strict delta validation alone does not establish archive eligibility.

## Current prerequisite evidence

The preregistered matrix and generated index are recorded in
`docs/experiments/worker/cancellation-notice-attention.md`. Private Codex and
Claude authentication status both exited 1 (unauthenticated). No attention
sample or native session was run in that preflight. Tasks 1.1–1.3 retain their outstanding real-provider acceptance. On 2026-12-14,
the coordinator explicitly authorized code and fixture implementation first.
Actual native consumption during question/permission waits remains unverified.
The requirement to return failed required waiting states for design review is
unchanged; fixture checks cannot mark provider acceptance complete.

## Implementation evidence

See [the verification record](../../../../docs/reviews/cancellation-notice-verification.md) for implemented paths, executed fixtures and unexecuted acceptance. Remaining unchecked implementation tasks include broader PostgreSQL, process-termination and race-matrix acceptance; they do not mean the documented code paths are absent.
