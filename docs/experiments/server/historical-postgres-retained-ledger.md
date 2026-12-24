+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "wall"
anchor = "postgres-retained-ledger-round-trip"
title = "PostgreSQL retained Ledger round trip"
status = "On hold"
reason = "The retained-Ledger rehearsal passed the payload and rollback checks. It is historical evidence and does not establish an approved upgrade path."
revisit_when = "For any retained-Ledger rollout, preregister its own schema identifiers and repeat backup, rollback, and restart checks on the actual pair."
+++

# Historical PostgreSQL retained Ledger rehearsal

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

<a id="postgres-retained-ledger-round-trip"></a>

## PostgreSQL retained Ledger round trip

The rehearsal in `c427d63e1` restored two independent PostgreSQL 19 copies and
compared `1fd1986e` with `e96815b5` using the combined 0016 to 0019 migration
candidate `6171685f`. One measured invocation preserved 89,253 Events and took
52.092 ms including process start and COMMIT. The writer lock held about 14 ms by
PostgreSQL log resolution. Migration history measured 2.251/3.454/1.676 ms across
the three entries. The injected failure rolled back and a new attempt reached
0019. The first timing wrapper stopped after the successful migration at an
incompatible awk invocation. The restored Server reached Ready and returned 9
Teams and 61 open Task IDs. The
[original timings](postgres-16-to-19-rehearsal.tsv) retain the measurement
boundaries (SHA-256
`68779f178b4725b12988e3053c328a9766fcf450e2fc4677a98a09d8d6a14146`). Backup,
process replacement, and reconnect time are outside the measured migration
duration.

**Decision.** The retained-Ledger rehearsal passed the payload and rollback
checks. It is historical evidence and does not establish an approved upgrade
path.

**Revisit.** For any retained-Ledger rollout, preregister its own schema
identifiers and repeat backup, rollback, and restart checks on the actual pair.
