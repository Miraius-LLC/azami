# Cancellation notice implementation verification

Candidate: the implementation on the `cancel-impl` branch following `7cada86`.
This record describes correctness fixtures, not performance or agent-attention
measurements. The coordinator authorized code/fixture implementation before the
native attention matrix on 2026-12-14.

## Implemented behavior

`task cancel` commits cancellation and one versioned notice registration together.
A matching retry returns the original notice. A bounded durable scan conditionally
reserves eligible notices before emitting a cancellation-purpose Delivery. It
revisits earlier registrations and uses the original ID after reconnect. Closed
ordinary work stays closed. Notice input uses existing identity, admission,
Receipt, abandonment and Run-end rules. Seating also checks unresolved notices
when there are no open Tasks; seating first durably invalidates the notice.

Inbox/status and cancel output expose notice IDs and state separately from the
original cancellation. Native rendering retains the frame and verbatim reason,
uses English/Japanese cancellation guidance, and omits a result-report command.
Closed-report recovery points to the selected Member's inbox. No interrupt,
rollback, new command or service lifecycle action is introduced.

## Executed fixtures

- Domain: closed work rejection, one notice, notice admission and Run-end fence;
  vacate/reseat/transfer after uncertain notice input with zero open Tasks;
  seating before reserved/unreserved notices, including reused sessions;
  receipt and abandonment resolution.
- SQLite storage: atomic cancellation/notice retry identity, incompatible reader
  rollback, competing initial reservations, reopening storage after registration
  commit and after first reservation commit, and same-ID fenced replacement.
  These reconstruct storage at committed boundaries; they do **not** terminate
  an OS server process or simulate a filesystem crash.
- Server: reconstructed transport discovers an unreserved notice and emits its
  original ID/purpose only after reservation; an older Worker is deferred without
  receiving work-shaped notice input.
- Worker: both languages preserve reason/frame, omit Report instructions and
  reject an unknown purpose. Existing native-input fixture checks remain enabled.
- Application/CLI: recipient/coordinator visibility, handover recipient, inbox
  cursor with separate cancellation/notice entries, Japanese output, and late
  report error code/exit status with inbox recovery.

The first full check failed on the bundled skill word budget and two inbox-count
expectations. A second attempt still exceeded that budget. A third attempt caught
an invalid new server fixture Task. The fourth run passed 777 tests and failed
two new CLI inbox-guidance assertions: selected-Member decoration overwrote the
new recovery command. That code path was corrected. Checks were not relaxed. Final command outcomes are recorded below.

## Unexecuted acceptance

Real Codex/Claude attention during question, permission and active-tool waits is
**unverified**. Tasks 1.1–1.3 and 5.1 remain incomplete. The preregistration and
blocked authentication preflight are in
[the attention record](../experiments/worker/cancellation-notice-attention.md).
A failure in a required waiting state must return to design review. Submission
or Receipt evidence never proves the previous work or tool stopped.

Disposable PostgreSQL checks and OS-process termination at the two commit
boundaries were not run locally. The full additional race/exclusion matrix in
OpenSpec is not claimed complete: unchecked tasks retain acceptance beyond the
focused fixtures above. No live user server, Worker, Herdr or configuration was
modified, and no push was attempted.

## Commands

- Focused cancellation tests in Formation, storage, application and Worker: pass
  (10 selected tests).
- Server reconstructed-transport and older-Worker notice tests: pass.
- Protocol regeneration: pass; generated files are included.
- Strict OpenSpec validation: pass (44 items).
- `mise run check`: pass, exit 0 (779 tests passed; 37 skipped, including
  disposable PostgreSQL checks). Generated-binding verification and doc tests
  passed through the workspace entry point.
