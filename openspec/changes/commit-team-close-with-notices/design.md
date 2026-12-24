## Design

Use the existing End writer and its prepared scope to validate the close. Record the notice for the current placements before appending End in the same transaction. A refused or rolled-back close leaves no notices. Replay uses the original End command and does not register more notices.

End removes the active seat projection. Store each notice's destination and placement with its existing Message record. Use that snapshot only for the corresponding notice, and match the currently observed Node, pane, window, and conversation before offering. A notice without a verified window remains recorded and unconfirmed. Normal Message Delivery and Member authority continue to use the active seat projection.

Wake the existing direct dispatcher after commit. A later subscription can find the same unexpired notice for the original window. The response reports the committed close without waiting for handoff, and late receipts retain their original Delivery reference.

## Test coverage after the change

- Retained: refusal leaves no notices, including when the coordinator returned to the same window with a different placement Event.
- Retained: the original window can receive the notice after Worker reconnection, and a late or unacknowledged Receipt settles the original Delivery.
- Retained: an unrelated Node's dispatch gate cannot hold up the Close reply, and retrying Close does not append a second End.
- Retained: a changed pane, window, or conversation cannot receive the notice from the original seat.
- Superseded: a subscribed recipient used to hold Close until receipt or the five-second deadline, and unsubscribed recipients skipped that wait. Both can now receive notices only after End commits.
- Superseded: a refused End used to retract advance notices and dispatch corrections. The shared transaction leaves no notice to retract or correct.
