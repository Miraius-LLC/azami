# Record runtime quota notices

## Why

A session-bound runtime rejection can explain why a Member cannot
receive work. Usage metrics and missing Receipts cannot establish the
reason by themselves.

## What changes

Report explicit quota rejections in ledger-backed status or inbox and
show any usable resume time. Keep notices independent of
[Message Delivery Receipts](../add-message-delivery/specs/message-delivery/spec.md#requirement-record-receipt-stages-from-matching-evidence).
