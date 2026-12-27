# Tasks

## 1. Messages

- [x] 1.1 Deliver the whole Message body to Claude Code and Codex
- [x] 1.2 Add the delivery row and write it with the Message
- [x] 1.3 Push committed Messages to the Worker and record the observed outcome
- [x] 1.4 Submit from the Worker without bind and admission writes
- [x] 1.5 Use the terminal host for agents that only support terminal input
- [x] 1.6 Tell the sender about non-delivery
- [x] 1.17 Reconcile uncertain Codex input by client ID or delivery reference without submitting it again
- [x] 1.18 Show waiting, handed off, started, and unknown in Message receipts,
  command lookup, and the sent list.
- [x] 1.19 Add a Message to a running Codex turn, and queue it when Codex refuses
- [x] 1.20 Check returned Claude Code Message offers against peer input and queue records for the original delivery reference. Preserve an unknown outcome when evidence is missing and avoid resubmission.
- [x] 1.21 Keep a Bind or Begin refusal scoped to its delivery. Record the delivery ID, kind, and reason, and verify that a later delivery can use the same Worker connection.
- [x] 1.22 Settle unoffered Messages as not delivered when their seat is removed. Settle an offered Message after definitive non-input evidence for the original offer. Verify temporary absence, preservation of closure notices, and refusal to send the original Message to a replacement conversation.

## 2. Tasks and Reports

- [ ] 2.1 Deliver Tasks and cancellations through the same path
- [x] 2.2 Deliver Reports to the coordinator's conversation
- [x] 2.3 Guide coordinators to end their turn when Reports arrive directly

- [x] 2.4 Keep native Claude offers, Reports, and delivery notices on the
  conversation recorded by the placement. Verify that stale TTY and Herdr
  offers cannot write input and that explicit reseating restores delivery.

## 3. Removal

- [ ] 3.1 Remove the rate limit, notice caps, notice expiry, and Delivery scans
- [ ] 3.2 Remove the earlier path after every Worker has been replaced
- [ ] 3.3 Remove read-command and polling instructions from the Agent skills
