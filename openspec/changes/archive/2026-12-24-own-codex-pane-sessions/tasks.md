# Tasks

**Status** Superseded by [owned Member sessions](../2026-12-27-own-member-sessions/proposal.md).
This change records the stock TUI experiment and its open gates.
Use the owned-client plan for implementation and release criteria.

## 1. Qualify supported versions and implement launch

- [ ] 1.1 In disposable Herdr, record exact versions and prove pre-turn TUI adoption and conditional enqueue. Freeze the native request after selecting the live target, complete an already-loaded-thread switch, `/clear`, or fork, then release the request. Require zero enqueues to both threads when the switch wins. With enqueue first, require only the original thread to receive the request, at most once. The [installed-build probe](design.md#installed-build-ordering-probe) accepted a stale enqueue after `/clear`. Keep seating and Delivery disabled until the contract passes.
- [ ] 1.2 Reuse Herdr launch if possible. Verify each private launch against the supported capability, current foreground TUI, and its exact attachment. Exercise the 30-second startup deadline, cancellation, cleanup of only launch-owned resources, TUI exit, and App Server or evidence loss. Check the route immediately becomes unready and the running TUI and draft are left alone on evidence loss.
- [ ] 1.3 Verify the opaque seat identity stays stable across the first hook and Worker restart while the same attachment remains live. Show the recovery guidance for re-observation versus explicit relaunch and reseating. Reuse the native ID and socket path in a different launch and return to a previously used thread. Check that the old seat's Member operations and undelivered Tasks are rejected.

## 2. Accept the first Task

- [ ] 2.1 Verify pre-send deferral or definitive refusal separately from enqueue acknowledgment or any failure after possible input. Lose the enqueue response, restart the Worker, and test a late correlated Receipt and no Receipt. Require zero re-enqueues in both cases and preserve uncertainty when the Receipt is absent.
- [ ] 2.2 With normal Codex hook trust and permission settings, verify that exactly one matching native ID is observable before the first hook. Seat a blank pane without starting a turn, assign one actual Task, and observe one native turn and one durable matching Receipt. Verify a seated Member command succeeds from the same thread, no input reaches a second pane, a draft is preserved, and an ordinary human turn or a mismatched hook does not record a Receipt for the Task.
- [ ] 2.3 Verify an opted-in pane cannot fall back to the standalone queue when stale, and confirm the stock launch and its existing delivery work. Document the verified Herdr launch. Repeat seating, delivery, Receipt and a Member command before claiming support for any other terminal.
