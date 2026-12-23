# Task CLI experiments

[CLI experiments](../README.md)

| Operation | p50 / p95 (ms) | RPCs | Adopted change |
| --- | ---: | ---: | --- |
| Task list, routine HTTPS fixture | 10.60 / 12.87 | 2 in the census | TCP_NODELAY: 51.42 / 54.09 → 10.60 / 12.87 ms. [HTTPS reads](../startup/tcp-nodelay-routine-reads.md#results) |
| Task wait, one Task, commit to matching body | 5.9 / 7.7 | 4 for the qualified explicit immediate path | Held read: 5,008.8 / 5,018.7 → 5.9 / 7.7 ms for the timed cohort. [Held-wait timing](held-task-wait-qualification.md#commit-to-body-latency) · [Explicit and targetless counts](open-task-wait-qualification.md) |
| Task close and cancel, seated | Not measured | 7 → 2 | Shared Formation entry: 3 → 1 connections per command. [Task completion](seated-task-completion-entry.md#results) |

- [Task wait backoff](task-wait-backoff.md) records draining pending report pages before idle backoff.
- [Held-wait prototypes](held-task-wait.md) and [targetless wait costs](open-task-wait-cost.md) retain earlier comparisons.
- [Formation hot paths](formation-hot-path-latency.md) and the [command census](../startup/all-commands-census.md#results) cover Task create, read, write, and list at their recorded baselines.
