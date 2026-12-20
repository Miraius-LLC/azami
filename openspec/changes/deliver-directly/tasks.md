# Tasks

## 1. Messages

- [x] 1.1 Deliver the whole Message body to Claude Code and Codex
- [ ] 1.2 Add the delivery row and write it with the Message
- [ ] 1.3 Push committed Messages to the Worker and record one outcome
- [ ] 1.4 Submit from the Worker without bind and admission writes
- [ ] 1.5 Write into the window from the Herdr plugin when the native route fails
- [ ] 1.6 Tell the sender about non-delivery
- [x] 1.17 Reconcile uncertain Codex input by client ID or delivery reference without submitting it again
- [ ] 1.18 Show waiting, handed off, started, and unknown, and list sent items
  - Message receipts and command lookup show the stage for each recipient.
  - Remaining work: list sent items.
- [x] 1.19 Add a Message to a running Codex turn, and queue it when Codex refuses

## 2. Tasks and Reports

- [ ] 2.1 Deliver Tasks and cancellations through the same path
- [x] 2.2 Deliver Reports to the coordinator's conversation
- [x] 2.3 Guide coordinators to end their turn when Reports arrive directly

## 3. Removal

- [ ] 3.1 Remove the rate limit, notice caps, notice expiry, and Delivery scans
- [ ] 3.2 Remove the earlier path after every Worker has been replaced
- [ ] 3.3 Remove read-command and polling instructions from the Agent skills
