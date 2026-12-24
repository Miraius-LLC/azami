## Design

Use the existing End writer and its prepared scope to validate the close. Record the notice for the current placements before appending End in the same transaction. A refused or rolled-back close leaves no notices. Replay uses the original End command and does not register more notices.

End removes the active seat projection. Store each notice's destination and placement with its existing Message record. Use that snapshot only for the corresponding notice, and match the currently observed Node, pane, window, and conversation before offering. A notice without a verified window remains recorded and unconfirmed. Normal Message Delivery and Member authority continue to use the active seat projection.

Wake the existing direct dispatcher after commit. A later subscription can find the same unexpired notice for the original window. The response reports the committed close without waiting for handoff, and late receipts retain their original Delivery reference.
