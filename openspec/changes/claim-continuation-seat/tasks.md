# Tasks

## 1. Qualify the evidence with the real Worker

- [ ] 1.1 With disposable Claude Code 2.1.348, qualify one provider-managed background handoff while A and B are alive. Show the nomination bound to A's placement and B's exact launch, followed by an automatic B hook claim. Verify B's registered native socket, Member Prepare/Execute and a native Task and Message Receipt in the real Worker and Ledger, without Herdr or pane typing.
- [ ] 1.2 Exercise two forks with no nomination, one nomination and racing claims, and contradictory provider evidence. Reject copied markers, wrong peers, stale source placement, a same-UUID resume, and a bg-spare without a valid claim record. Verify a nominated bg-spare can complete without source argv.
- [ ] 1.3 Exercise B replacement just before final verification, Worker reconnection or restart with a stale grant, and response loss before and after commit. Verify read-only reconciliation at the original Command ID, one placement, and rejection of A's placement credentials and reservations after commit.

## 2. Verify the delivery race on both databases

- [ ] 2.1 On SQLite and PostgreSQL, race old input admission and transfer in both orders through the real Worker and Server. Verify that definitive Task non-submission is the only Task replay path, unresolved and started attempts stay with A, and an old Receipt can only attach to its original Delivery.
- [ ] 2.2 Verify a pending unadmitted Message notice moves once, preserving expiry, capacity, retry budget and next retry time. Verify admission-winning, expired and uncertain notices remain on A, Coordinator authority gains no Owner-only behavior, and B alone can take new admitted input after transfer.
