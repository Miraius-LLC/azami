# Tasks

## 1. Launch and prove the attachment

- [ ] 1.1 In a disposable Herdr session, establish which launch or TUI evidence proves adoption of the fresh root thread before the first turn. Exercise switching to an already loaded thread, `/clear`, and appearance of a fork sharing a session ID. Confirm that invalidation takes effect before a subsequent native submission. Use the current Herdr launcher if it proves this association. Keep the feature disabled if the evidence is unavailable.
- [ ] 1.2 Provide one opt-in launch path with a private per-pane App Server and the stock TUI. Use the existing pane context, working directory, and normal approval and hook settings. Verify startup failure and TUI exit clean up their own server and socket, App Server exit invalidates its route, and Worker restart leaves the live TUI and draft intact. Document the one supported launch path without requiring users to supply observed identifiers.
- [ ] 1.3 Publish the verified pre-turn binding through the existing Herdr provider and use the same identity after the first hook. Verify that unverified, switched, detached, and replaced panes are unavailable for this route. Verify that a replacement with the same socket pathname or native session ID cannot inherit the old binding.

## 2. Deliver and accept the first Task

- [ ] 2.1 Route an admitted Task to the verified Codex endpoint and exact thread, using its existing native queue and hook Receipt. In isolated tests, distinguish unavailable-before-input, a definitive refusal after admission, an acknowledged enqueue without a Receipt, and a lost reply after possible enqueue. Verify the last two cases remain distinct from `turn_started` and loss never triggers another submission or terminal fallback.
- [ ] 2.2 In disposable Herdr, Azami Server, Worker and ledger fixtures, seat a blank pane. Confirm zero turns before assigning one actual Task through Azami. Verify one native turn and one matching durable `turn_started` Receipt, a Task read or write from the verified seat, no input in a second pane, and a preserved draft in the intended pane. Exercise the normal Codex permission flow. Record versions and the command sequence.
- [ ] 2.3 Repeat with a switch or replacement between seating and input and confirm neither the old nor the new thread receives the intended Delivery after invalidation. Exercise two owned panes with ordinary shared Codex settings, and a stock Codex pane. Verify separation of endpoints, pane environment and Receipts, and preserve the stock path. Document the supported Herdr setup and the explicit relaunch and seating steps.

## 3. Conditional Compact follow-up

Section 3 does not gate shipment of blank seating and first Task delivery.
The first check can conclude that the feature stays unavailable.

- [ ] 3.1 With the stock TUI attached, race a human turn against typed Compact after an idle observation, in both orders. Require a clear busy refusal or serialization without interruption, with draft and approval behavior intact. Record the runtime evidence and leave the flag unavailable if this check cannot prove the guarantee.
- [ ] 3.2 If 3.1 passes, add the explicit close option with one recorded Compact intent for the pinned current assignee. Verify coordinator and placement changes, another active Task, unresolved input, concurrent manual activity, and unsupported runtimes never cause Compact on an ineligible target. Keep the close result independently readable. If wire or storage changes are needed, document and test their rollout policy.
- [ ] 3.3 If 3.1 passes, verify acknowledgement and completion separately. Check a committed close with a skipped or failed Compact, a lost response with and without correlated completion, and repeated close after Worker or Server restart. Confirm one native attempt and no fabricated success, and document the separate visible results.

## Workflow follow-up

- Verify a fresh seat, first Delivery, Receipt, and seated command in another
  terminal before documenting that terminal as supported.
