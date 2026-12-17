# Tasks

## 1. Verify the hook and background binding

- [ ] 1.1 Extend the existing hook ingress with body-free use evidence and peer verification. Through a real Worker and Server without Herdr, test the first unmarked input to an actual Claude background fork, seating, a normal Member Execute, and native Task and Message delivery with matching Receipts.
- [ ] 1.2 Use actual Worker rendering for Task, Message and move notices. Verify each marked prompt correlates to the original Bind and admission, does not move a seat, and records its Receipt only on the original Delivery. Reject fake, malformed and correlation-unavailable frames as use. Verify an unmarked peer input can trigger the move.
- [ ] 1.3 Test first hooks with immediately available, delayed and missing PID, peer and lineage. Keep the original prompt ID and ingress order on recovery within the bounded window. Require a fresh prompt after expiry or generation replacement. Reject wrong peers, another Node, another UID and an unrelated same-UID target.

## 2. Verify cross-Team move and Delivery on both databases

- [ ] 2.1 Run SQLite and PostgreSQL acceptance with the same conversation seated in several Teams. Move every eligible seat together, preserve Member and Role, and leave a Team-local conflict unchanged while notifying its coordinator. Reject changed source or target bindings, placement Events, generation or revisions under the writer.
- [ ] 2.2 Test racing forks, A→B→A, delayed hooks, same-branch use advancing the watermark and Worker reconnect or restart. Reconcile lost responses before and after commit without expanding the committed scope or duplicating notices.
- [ ] 2.3 Race old CLI and old input admission with the commit. Verify proven-unsent successors, admitted or uncertain attempts remaining on the original Delivery, and late Receipts staying there. Check the original Message deadline, slot and retry state, and verify Coordinator and Owner behavior stays within its original scope.
