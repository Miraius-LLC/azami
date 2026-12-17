# Tasks

## 1. Verify the hook and foreground attachment

- [x] 1.1 Extend the existing hook ingress with body-free use evidence and peer verification. Through a real Worker and Server, independently verify foreground attachment for actual Claude clear, fork and resume. Test the first unmarked input, seating, a normal Member Execute, and native Task and Message delivery with matching Receipts. Verify a detached runtime cannot change a placement, authorize a Member operation or receive new Delivery, and document existing recovery and the disableAgentView setting.
- [x] 1.2 Use actual Worker rendering for Task, Message and move notices. Verify each marked prompt correlates to the original Bind and admission, does not move a seat, and records its Receipt only on the original Delivery. Reject fake, malformed and correlation-unavailable frames as use. Verify unmarked explicit and peer input can trigger the move. Compare those inputs with a real Claude-generated background completion after a foreground switch. Verify the completion and unrecognized versions or payloads do not move seats or advance the use order. Assert that only the classification and hook identity cross the local relay.
- [x] 1.3 Test first hooks with immediately available, delayed and missing PID, peer and lineage. Keep the original prompt ID and ingress order on recovery within the bounded window. Require a fresh prompt after expiry or generation replacement. Reject wrong peers, another Node, another UID and an unrelated same-UID target.

## 2. Verify cross-Team move and Delivery on both databases

- [x] 2.1 Run SQLite and PostgreSQL acceptance with the same conversation seated in several Teams. Move every eligible seat together, preserve Member and Role, and leave a Team-local conflict unchanged while notifying its coordinator. Verify a subsequent B-to-C move leaves both the skipped A seat and the pre-existing B seat intact. Reject changed source or target bindings, placement Events, generation or revisions under the writer.
- [x] 2.2 Test racing forks, A→B→A, delayed hooks, same-branch use advancing the watermark and Worker reconnect or restart. Reconcile lost responses before and after commit without expanding the committed scope or duplicating notices.
- [x] 2.3 Race old CLI and old input admission with the commit. Verify proven-unsent successors, admitted or uncertain attempts remaining on the original Delivery, and late Receipts staying there. Check the original Message deadline, slot and retry state, and verify Coordinator and Owner behavior stays within its original scope.

## 3. Address implementation review

- [x] 3.1 Corroborate positive provider lineage and reject unrelated resumes in the same launch.
- [x] 3.2 Resolve the continuation anchor from Server-recorded foreground observations and document the Node trust boundary.
- [x] 3.3 Fence Member credentials and legacy writes with the placement Event, and verify retired credentials and input permits after a round trip.
- [x] 3.4 Enforce the prompt freshness deadline under the Ledger writer.
- [x] 3.5 Document the input classifier's residual risk and verify the final batch 37 merge.

## 4. Resolve follow-up review

- [x] 4.1 Specify the Worker authority granted at enrollment and the accepted residual risk of classifying input.
- [x] 4.2 Pin each stored branch to its process launch and transcript file identity. Reject recreated or replaced branches.
- [x] 4.3 Check transcript identity and read fork ancestry through the same open files.
- [x] 4.4 Verify the batch 36 to Picker to Continuation migration history on both backends.
