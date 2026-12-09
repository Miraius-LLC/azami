+++
date = "2026-12-08"
area = "Formation CLI"
title = "Route Formation write commands through shared operations"
status = "Adopted"
experiment = "Exercise the shared Connect client with one fixture per transport contract."
result = "The RPC fixture rejects an ineligible seating target and a Worker end request, and records one seating batch and one Run end across matching replays. Live Run acceptance and latency are unverified."
reason = "CLI and picker callers need the same authorization, ledger outcomes, and recovery behavior."
+++

Carry the batch and opaque revisions for a confirmed seating plan. An end
request identifies the Run and keeps the command identity for recovery.
The CLI prints the command ID after success. When a response is lost, its
recovery command repeats the original Run and command ID.
Dispatch uses the existing credential and deadline.

After possible dispatch, automatic resends require a negotiated replay
guarantee. An uncertain Run end still reports retry safety as false
because repeating the original CLI invocation may generate a new command
ID. The recovery command explicitly supplies the original ID. For that
ID, the ledger returns the recorded result if the actor and intent match,
before it evaluates the current Run state. A changed intent is rejected.

The fixtures check the transmitted seating preconditions, the preserved
Member credential in client requests, and the ledger result after an
Operator repeats a request, including replaying a seating plan after the
Run has ended.
Recognized Run rejections retain their public code and offer corrective
guidance without exposing server prose.

Run authorization and ledger writes belong to the shared application.
The transport uses the authenticated caller and translates requests and
outcomes. Seating needs the same revision representation on both the
read and write paths. The seating CLI requires the authorized observation
view. Assignment creation and reporting are tracked separately.
