+++
date = "2026-12-30"
topic = "worker"
trial_kind = "diagnosis"
title = "Retire the unused Unix owned Codex relay"
status = "Adopted"
reason = "Default and seat-selected managed launches bypassed the legacy relay. The managed Worker replacement fixture covered delivery on the current path."
+++

# Retire the unused Unix owned Codex relay

## Preregistration

Before deleting the local relay, run both public Unix launch paths with
a responsive legacy relay beside them. A request to that socket fails the
launch fixture. Mutate the seat-selected route to perform the old lookup
and require the fixture to fail. Verify that managed Worker replacement
continues to use its current admission and Receipt paths.

## Conditions

The baseline was `c76c90abd2fa8c6d22b955e730c765f830a75f51`.
The macOS launch checks used isolated directories, a substitute Codex, and
a local socket that answered the old probe. They covered default launch and
seat-selected resume through process exit. The replacement check used a
disposable Server, Worker, and SQLite Ledger.

## Results

| Check | Result |
| --- | --- |
| Managed Codex launch tests | 12 passed on the baseline with the new relay check |
| Seat-selected resume with the old relay lookup restored | Failed when it reached the legacy socket, exit 101 |
| Native and Herdr seats after recovery and Worker replacement | Both Task routes kept working in the existing integration fixture |

The launcher evidence is in `mini-baseline.log` and `mini-mutation.log`.
The managed Worker replacement check is
`native_and_herdr_seats_keep_both_task_routes_after_recovery_and_worker_replacement`
in [the native seat acceptance tests](../../../apps/azami/tests/shared_entry_compat/native_seat_acceptance.rs).
The recovery and installer fixtures now check whether the managed child
reopens delivery admission and whether the same Receipt listener survives.

The first stage added 193 lines and removed 2,533 lines. The second
commit removes the historical Unix terminal fixture, its four test
registrations, and its former handoff fixture. The terminal fixture required
the retired socket before attempting delivery. Current Unix qualification and
parent-exit coverage remains in
[managed Codex lifetime tests](../../../apps/azami/tests/owned_codex_lifetime.rs).

## Decision

Remove the obsolete Unix relay and handoff records. Keep the Windows owned
route and its existing tests. Keep the current managed Codex and Worker
protocol, command surface, and Ledger baseline.

## Revisit

Repeat the legacy-socket check if a Unix entry point starts registering
owned conversations or if a managed launch changes its seat-selection path.
