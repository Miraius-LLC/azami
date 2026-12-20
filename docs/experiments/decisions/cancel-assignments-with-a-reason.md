+++
date = "2026-12-12"
area = "Formation"
title = "Support reasoned cancellation of open Assignments"
status = "Adopted"
experiment = "Reproduce the cancellation gap and verify authorization, replay, Delivery admission, and Run end using SQLite and PostgreSQL fixtures."
result = "The CLI can record cancellation as a terminal Assignment outcome with a reason. Authorized inbox and status reads expose that reason. Cancellation prevents later admission and replacement offers while preserving prior Reports."
reason = "Give the Operator or coordinator an explicit way to end open work while preserving the reason and the Ledger history."
details = "[Assignment cancellation verification tasks](../../../openspec/changes/archive/2026-12-21-cancel-formation-assignments/tasks.md) · [Assignment cancellation specification](../../../openspec/changes/archive/2026-12-21-cancel-formation-assignments/specs/formation-run-lifecycle/spec.md#requirement-cancel-an-open-assignment)"
+++
