# Deferred delivery recovery verification

Candidate: `recover-deferred-deliveries`, implementation following the accepted
successor design. No running user server, Worker or native agent was exercised.

## Implemented boundaries

- Only a deferred current head with definitive non-submission evidence can gain
  one successor. Independent registrations for the same Task generation block
  recovery. Reports, closed Tasks and changed bindings stop new admission.
- Successor registration and fenced reservation share the storage writer
  transaction. Response retries do not create another successor. Reconnect
  reoffers that successor through the existing input fence.
- Readiness uses native route selection without binding, admission, queue input
  or socket writes. Absence of a Receipt, disconnect, elapsed time and abandonment
  never establish non-submission; the existing post-admission proof path remains.
- Repeated identical readiness results append no Events. The classified state,
  exact non-submission evidence and lineage remain durable; timers and counters
  are reconstructed conservatively. Candidate pagination uses a stable Ledger
  cursor and skips completed registrations.

## Executed checks

Focused SQLite server tests passed for the seven-Task fixture with two capacity
deferrals, an unresolved successor on the same connection, and recovery after
more than one candidate page (39 Tasks). The fixture records the first successful
handoffs directly, drives real storage/application/scheduler code for the last
two, and verifies distinct successor identities, preserved Task/Message IDs,
one input admission per delivered successor, and no extra attempt after a
bounded wait. These are correctness tests, not real-agent end-to-end trials.
Concurrent replies use the same admission fence as the production RPC.

Domain tests cover all six deferral causes, separate post-admission evidence,
unknown/abandoned input, successor uniqueness, report cancellation of admission,
competing independent registrations, Task cancellation and Run end. Worker
fixtures cover read-only Codex route checks (missing/available executable,
oversized body, invalid frame) and a Claude socket check with no connection or
write. Reader-registry coverage rejects unsupported old readers. CLI coverage
checks English/Japanese state rendering and JSON identity without claiming a
turn-start Receipt.

Protocol bindings were regenerated. Strict OpenSpec validation passed (43 items);
the dependent message-delivery delta still needs its base change archived first.
`mise run check` completed with exit 0: 770 Nextest tests passed, 37 skipped,
followed by successful documentation tests. Formatting, Clippy and the generated
binding equality check passed in that run. PostgreSQL was explicitly skipped.

Earlier workspace-check attempts failed on lint, a read-router test call site,
a CLI rendering variable, and newly added test setup: bypassing the RPC admission
fence, advancing the fake clock before initial scanning, accessing private test
state, and using an Operator principal for a Member inbox. These were corrected;
failed attempts are not counted as successful validation.

## Unexecuted checks and limits

PostgreSQL execution is unverified: the disposable service was unavailable
(Docker socket absent; installed libpq supplied no PostgreSQL server). The
`postgres_deferred_capacity_burst_recovers_once` test is ignored by default and
available to the documented PostgreSQL CI entry point. No existing service or
user configuration was changed to enable it.

The complete planned matrix has not been executed: a combined real Worker/native
route-repair trial, fault injection around every process-restart/commit boundary,
all conflicting or late readiness replies, and PostgreSQL pagination/race cases
remain follow-up verification. Existing workspace tests cover related native
admission, reconnect, evidence validation and authorization contracts; passing
those does not substitute for these unexecuted recovery-specific combinations.
OpenSpec tasks with incomplete acceptance coverage remain unchecked.

No performance or latency claim is made. No push, including dry-run, was run.

## Review follow-up: completion expiry and mixed Worker capabilities

The completion path now claims a check under the scheduler's mutex before any
storage wait. Expiry cannot discard it until the committed result is published.
If completion is canceled or fails, its generation is disconnected so the
existing durable fenced reoffer path owns any uncertain reservation; elapsed
time still establishes no input evidence.

Reoffer candidates carry their successor classification from the replayed
lineage. The subscription checks the recovery capability before reserving a
successor on a replacement generation. Original reoffers retain their existing
capability requirements.

Focused SQLite tests passed (4 passed, 1 PostgreSQL test ignored). A deterministic
barrier pauses completion after reservation commit and before publication, moves
the scheduler beyond the check deadline, then verifies that the same connection
receives the successor once. The mixed-capability test reconnects an old Worker:
it receives an original offer, skips the successor without moving its fence,
and a subsequent capable Worker receives that same successor. Neither test
uses a running user service or real native input.

After these two fixes, `mise run check` was executed once and exited 0:
771 Nextest tests passed, 37 skipped; documentation tests, Clippy, formatting,
OpenSpec and generated binding checks passed. PostgreSQL execution remains
unperformed because no disposable PostgreSQL service is available. The focused
and workspace tests do not claim coverage of the other previously listed
unexecuted recovery combinations.
