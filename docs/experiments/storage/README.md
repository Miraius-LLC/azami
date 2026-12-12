# Storage experiments

Experiments for the storage adapter in `packages/storage`.

[Experiment guide](../README.md) · [Decision index](../decisions/README.md)

## Records

- [SQLite ledger reads during replay](ledger-replay-read.md)
- [Member credential writer hold on full replay](member-credential-writer-fallback.md)
- [Member credential writer hold time](member-credential-writer-hold.md)
- [SQLite ledger append and replay baseline](sqlite-ledger-baseline.md)

## Raw samples

- [samples.csv](fixtures/ledger-replay/samples.csv)

<!-- Generated topic decisions -->

## Adopted

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-07 | Instructions | Decode fixed SQLite ledger columns by position | Adopted | The improvement exceeded the adoption threshold and preserved normalized output. Most of the remaining read cost is in SQLx fetching, at about 17,000 instructions per event. Stop tuning this path in Azami for now. | [Record](../decisions/decode-sqlite-ledger-columns-by-position.md) |

## On hold

| Date | Category | Title | Decision | Reason | Details |
| --- | --- | --- | --- | --- | --- |
| 2026-12-07 | Latency | Use SQLite WAL with synchronous=NORMAL | On hold | Revisit after measuring again with one transaction per command. | [Record](../decisions/sqlite-wal-and-normal-synchronous.md) |

## Revisit conditions

- **Use SQLite WAL with synchronous=NORMAL** — Compare SQLite WAL synchronous modes after each command uses one transaction. ([Record](../decisions/sqlite-wal-and-normal-synchronous.md))
