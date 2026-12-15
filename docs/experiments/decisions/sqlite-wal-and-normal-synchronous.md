+++
date = "2026-12-07"
area = "Storage"
title = "Use SQLite WAL with synchronous=NORMAL"
status = "On hold"
experiment = "Consider SQLite write-ahead logging with synchronous=NORMAL after changing each command to use one transaction."
result = "The comparison against the revised transaction path is pending."
reason = "Revisit after measuring again with one transaction per command."
topic = "storage"
trial_kind = "latency"
revisit_when = "Compare SQLite WAL synchronous modes after each command uses one transaction. Apply adoption criteria to write latency, read p99, and the longest observed read wait during concurrent writes."
+++

## Read waits during commits

The Worker connection smoke tests on macOS recorded SQLite credential reads
of 1.47 and 1.05 seconds during parallel execution. A separate regression
test with two connections and `BEGIN EXCLUSIVE` showed that the rollback
journal blocks a reader during the exclusive phase of a commit. With
WAL and full synchronization, the reader could see the last committed
snapshot during the write.

The [production SQLite adapter](../../../packages/storage/src/sqlite.rs)
keeps the default rollback journal for a database that has not been
switched to WAL. SQLx defaults to a maximum of 10 pool connections and a
5-second busy timeout. Production reads can therefore also wait a second
or more during a commit. A wait of the observed length would likely show
up as latency under the [default client deadlines](../../../packages/config/src/resolve.rs)
of 30 seconds for replayable calls and 10 seconds for non-replayable
calls. This is an inference from the fixture.

In the next comparison, run reads alongside commits and record read p99
and the longest observed read wait alongside write latency. Include
these read metrics in the adoption criteria for both synchronization
modes.
