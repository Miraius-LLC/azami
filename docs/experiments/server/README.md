# Server experiments

Experiments for `apps/server` and its interfaces with Workers.

[Experiment guide](../README.md) · [Improvements index](../improvements/README.md)

## Records

- [Idle Delivery recovery cost](idle-delivery-recovery-cost.md)
- [PostgreSQL CLI smoke timeout during input abandonment](postgresql-cli-smoke-input-abandonment-timeout.md)
- [Report recovery across Server replacement](report-recovery-deadline.md)
- [Server replacement drain](server-replacement-drain.md)
- [SQLite server startup baseline](sqlite-startup-baseline.md)
- [Server projection of Worker observations](worker-observation-projection.md)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-11 | Latency | Shorten the request drain during server replacement | Adopted | The open API subscription consumed the previous nine-second grace. Two seconds cleared the paired acceptance threshold, and Delivery, Receipt, and Report recovery checks passed on both databases. The experiment records the initial PostgreSQL Report timeout. | [Record](../decisions/server-request-drain.md) |
