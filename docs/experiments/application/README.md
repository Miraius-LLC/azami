# Application experiments

Experiments for the shared Formation use cases in `packages/application`.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2027-01-01 | Latency | Read a Task's Reports in one Ledger view | Adopted | Task read authorizes and reads Report bodies in one transaction instead of two. The paired median saving was 2.288 ms on PostgreSQL 19 and 0.159 ms on SQLite. | [Record](../application/task-read-single-view.md) |
| 2026-12-30 | Latency | Index Member overview records in one history pass | Adopted | With 12,083 Events and 80 open Tasks, the median Member projection fell from 141.664 ms to 3.621 ms and Task order and latest Report selection matched. | [Record](../application/member-overview-retained-history.md) |
