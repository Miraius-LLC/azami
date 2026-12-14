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

## Unsupported-Worker review correction

Following review of `5e12cec`, unsupported cancellation capability is persisted as
`cancellation_notice_unsupported` v1, a separately reader-gated event kind, and
exposed as `worker_cancellation_unsupported`. It does not reinterpret historical
`no_eligible_native_route` records. Notice inbox entries retain their deferral
reason; CLI JSON and English/Japanese text distinguish updating the Worker from
repairing a native route. Deferred notices still do not participate in automatic
redelivery after either repair. No recovery integration is added here.

Focused server/CLI cancellation fixtures and the storage codec test passed. They
cover replayed unsupported reason, inbox cursor visibility, no rediscovery under
a new Worker generation, distinct route failures, bilingual update/no-resend
guidance, and rejection by the frozen generic v1 codec. Protocol bindings were
regenerated. Real agents and disposable PostgreSQL remain unexecuted.

Review correction `mise run check`: executed once, exit 1 (780 passed, one
failed, 37 skipped). The failure was
`coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes` at the
source-Run status equality assertion around follow-on Run creation. Between the
two snapshots, background cancellation dispatch advanced the ledger sequence
from 36 to 39 and changed pending Delivery evidence. This is separate from the
unsupported-reason assertions, which passed. The full check is not claimed to
pass; stages after this failure were not executed. Isolated rerun via `cargo nextest run --locked -p azami --test cli_smoke`
filtered to that test: exit 0, one passed. The concurrent snapshot assertion was
not weakened or removed, and the requested full check was not repeated.

## Source-Run snapshot race correction

Following `b9f0592`, the CLI smoke contract uses option (a): compare the source
Run's complete ledger history instead of equating status snapshots. Follow-on
creation must not change the source Run's definition, seats, Task lifecycle,
Reports, cancellation facts or existing history. The comparison requires an
identical existing prefix and permits only a narrow list of Delivery progress
Events for cancellation notices already registered in that prefix. New notices,
ordinary-work Delivery changes, abandonment and every other lifecycle mutation
are rejected. This also detects changes that status counts alone could hide.

The fixture explicitly records a cancellation Receipt between the before/after
reads and asserts that the Receipt is in the appended interval. Thus the test
always exercises advancing notice evidence, independent of scheduling. No wait,
timeout increase, retry loop or successful rerun is used to hide the race. The
follow-on response's exact replay equality and source/actor checks remain.

The two source-status comparisons surrounding Report wait/history reads now use
the same ledger contract. Other full-output comparisons in `cli_smoke` were
inspected: the seating-plan status comparisons have no Tasks or notice
registrations; exact command-result replay comparisons check committed command
results rather than live status; help/error/configuration comparisons have no
Formation background state. None needs a delivery exception. Partial member-add
status assertions concern seating/Task facts before cancellation.

Focused current and legacy-member CLI contract tests: two passed. The same
fixture remains used by the ignored disposable PostgreSQL variant, which was
not executed locally. `mise run check` ran once and exited 0: 781 passed,
37 skipped; subsequent doc tests also passed. No full-check retry was used.

## Inbox cursor race correction

The CI failure at `f153dab` exposed a second live-status assumption: a cursor
read could include cancellation registration plus any later notice progress,
including progress of an older canceled Task. The fixture no longer requires
exactly two inbox entries or assumes the first entry is the new cancellation.
Instead, it requires exactly one matching cancellation and registration, strict
sequence ordering/uniqueness after the cursor, and verifies every additional
entry against the persisted Event and its registered notice Task, recipient and
Delivery. Unrelated lifecycle or ordinary-work Events fail the comparison.
A missing cancellation, missing registration, duplicate registration or unknown
extra Event cannot pass by increasing an expected count.

An older notice Receipt is explicitly committed after the cursor and before the
new cancellation, and its presence in the result is required. This deterministically
exercises both the extra-entry and displaced-first-entry cases without timing,
waiting or retrying. The legacy member-add replay now also requires exact source
ledger equality, in addition to identical returned member IDs, command results,
seating revision and six seated roles. That phase has no Tasks or notices, so
any duplicate seat or other Event is rejected directly.

Related assertions were inspected in CLI smoke tests and application Run command
tests. Source Run wait/history/follow-on comparisons already distinguish notice
progress. Seating-only full-status comparisons and member-add count/Delivery
assertions run before Task creation. Exact command-replay results are historical,
not live status. Application inbox count fixtures have no connected Worker or
dispatch scanner. No further live inbox-total assertion was found in CLI tests.

Verification: both focused CLI contracts passed. `mise run check` ran once
and exited 0 (793 passed, 37 skipped; doc tests passed). No retry or timeout
increase was used. Real agents and disposable PostgreSQL were not exercised
by this correction.
