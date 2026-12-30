+++
date = "2026-12-31"
topic = "server"
trial_kind = "wall"
title = "Overlap a snapshot backup with Server replacement"
status = "Adopted"
reason = "The pinned no-migration pair recovered a new backup after snapshot loss and rolled back on the current Ledger with all four writes preserved."
revisit_when = "Repeat the exporter-loss and same-Ledger rollback tests for a new candidate or a different rollback binary."
+++

# Overlap a snapshot backup with Server replacement

## Preregistration

Compare three sequential backup-and-replacement runs with three runs that
export a stopped-Ledger snapshot before restarting the Server. Use the
existing restart scenario at
`tests/e2e/src/scenarios/server/restart.rs` as the entry point. Use the
same clean build, `549c7a4c9434aeb01cf8852299ea568bc4803ef2`, for both
conditions. The treatment changes only the order of the backup and restart.

Run the conditions sequentially on macOS arm64, with PostgreSQL 19 in a
disposable Linux VM using two CPUs and 3 GiB RAM. Use three substitute windows with Claude
and an existing Worker connection. Size the fixture near 217 MiB
with synthetic data. Record monotonic stop-confirmed-to-listening time and
Worker reconnection separately. Restore each archive to another database
and compare all public table contents and the Ledger sequence. Inject a
snapshot export failure before starting the candidate and a dump process
failure after it has accepted a write. Keep the latter write in the live
Ledger when retrying the same snapshot. The three trials per condition
describe observed variation, without estimating percentiles.

The release order is unchanged. Require equivalent restoration and a
recovery plan for loss of the exported snapshot during the overlap before
adopting it as the default.

## Results

The Mac was an Apple M1 Max with 10 logical CPUs and an isolated
PostgreSQL 19.0 VM. This shared host was not reserved exclusively. The
246.3 MB synthetic database approximated the 227.7 MB reference by
physical size. Its compression ratio and row mix are not representative
measurements. Samples are in the [timing table](server-replacement-snapshot-backup-samples.tsv).

| Method | Ready, ms | Worker reconnected, ms | Restored |
| --- | --- | --- | --- |
| Sequential | 11,364 / 9,058 / 13,407 | 12,122 / 10,286 / 14,139 | 3/3 |
| Overlapped | 355 / 457 / 519 | 493 / 551 / 878 | 3/3 |

The stop-confirmed clock includes 54–93 ms to read reference data.
The independent A/A run was not measured. The three baseline readings
spanned 4,349 ms. The timings are local measurements. The snapshot and
rollback properties do not depend on that timing.

In all three overlapped runs the dump remained in progress at readiness.
All restored copies matched the stopped table contents and sequence after
applying the saved sequence state. The current database retained the write
accepted after readiness while the restored database contained only the
stopped state. When the snapshot export failed, the replacement waited
for the stopped full dump. When the dump was killed after a new write, the
same exporter supported a successful retry. The archive from the retry
contained sequence value 10, while the stopped database had value 9.
The two fault-injection cases exited 0.

The first setup attempt was invalid because the fixture created a
synthetic relation before Ledger initialization. A second attempt stopped
early because the reference included the retiring reader. Both were
excluded and their logs retained. The final verification takes the
reference after the old process exits.

## Decision after the first comparison

The first comparison kept sequential backups for the scheduled replacement
pending a same-Ledger rollback test. An overlapped dump alone cannot retain
the stopped recovery point after the exporting session fails. Continue to
use sequential backup for any migration. An exact retry of a failed dump
requires the original export. If it has been lost, preserve the current
Ledger and its accepted writes.

## Revisit conditions

Confirm recovery of the stopped state after destroying the exporter, while
preserving writes accepted after readiness. Repeat on PostgreSQL 19 with
the same replacement command and a comparable fixture. The original logs
are restricted operational artifacts available from the maintainers.

Original log manifest SHA-256 is `8b2c23709d96764e27d3c566b1463949505259f1a4e82110ce91b91dc333bc7b`.

## Pinned rollback pair after loss of the snapshot exporter

A follow-up on 2026-12-31 exercised the previous clean binary
`3922c41379e4d7f79c23c67b15bb8a61936eac40` and the clean replacement
`549c7a4c9434aeb01cf8852299ea568bc4803ef2`. The disposable PostgreSQL 19.0
database was 227,129,887 bytes and used the same VM constraints. This
single qualification case did not contribute another timing sample.

A backup taken while the previous Server was live was verified and
restored to a separate database. With backup in progress at the stopped
snapshot, the replacement committed one Message, one Task, one Result,
and one Task closure. Terminating the exporter and importer made the
snapshot ID unusable. A new backup of the current Ledger restored to a
separate database with the accepted Message and the same Event, command,
Message body, and Report content as the current database.

The previous binary started on the current Ledger with no restore or
migration. The migration versions and checksums and the active Event
registry were unchanged. Its CLI read the Message, the Result, and the
closed Task written by the replacement, then recorded a new Message,
Task, Result, and Task closure exactly once. The case exited 0.

For this pair, overlapping backup is the preferred sequence once the
pre-stop backup is verified, the identity sequence state is captured,
and an operator has a qualified execution route. If the exported
snapshot is lost, keep the serving Ledger and immediately back it up.
Use the retained current Ledger for a qualified rollback. This policy
does not apply to a pair with a migration or incompatible active Events.

Follow-up log manifest SHA-256 is `9becc5850ce3712a9661b86ac0b73a987c2ad511d056897fcfd01c496202a501`.
