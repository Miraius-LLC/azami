+++
date = "2026-12-07"
area = "Storage"
title = "Enable SQLite WAL with full synchronization"
status = "Declined"
experiment = "Series C in docs/experiments/storage/sqlite-ledger-baseline.md compares the SQLite command path at 98a83cd with WAL and synchronous=FULL using alternating paired trials."
result = "At 100 events and four events per command, the paired median saving was 4.99 ms per event against a frozen A/A width of 172.66 ms per event. The corresponding 1,000-event result cleared its width. For 12 events in four-event commands, fsync calls fell from 12 to five in both trace repetitions."
reason = "Keep the current journal settings for v0.0.1. The 100-event result falls short of the adoption criterion. Revisit under quieter matched conditions with a fresh A/A baseline, full synchronization, and recovery verification."
topic = "storage"
trial_kind = "latency"
revisit_when = "Repeat the SQLite command workload under quieter matched conditions with a fresh A/A baseline and full synchronization. Recheck recovery and retain the registered write threshold. Add read p99 and the longest observed read wait during concurrent writes to the adoption criteria."
+++

## Read waits during commits

The [Worker fixture observation](sqlite-wal-and-normal-synchronous.md#read-waits-during-commits)
shows why the next full-synchronization comparison needs concurrent reads.
Measure read p99 and the longest observed read wait under the same write
workload for the default rollback journal and WAL. Use those results
alongside the registered write threshold and the recovery checks.
