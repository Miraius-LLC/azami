+++
date = "2026-12-12"
area = "Storage"
title = "Keep the PostgreSQL connection preflight"
status = "Declined"
experiment = "Consider using the pool's first connection to classify connection failures without a separate handshake. Compare the SQLx 0.9.1 pool path with the direct connection and check a disposable PostgreSQL 19.0 database."
result = "On d96fe0d4, one successful explicit migration on an empty database added two authenticated sessions in pg_stat_database. Connection-refusal and deadline classification tests passed on 8feff2f9. Latency was not measured."
reason = "The SQLx pool retries connection refusals and some transient PostgreSQL errors until its deadline. Its public API cannot adopt the connection created by the preflight. Keep the direct preflight so the CLI can distinguish these failures from a timeout."
+++

Measure from a separate database so the statistics query does not add a
session to the target. Revisit when the driver can report the original
connection failure from pool initialization or let the pool adopt a
connection. [PostgreSQL storage adapter](../../../packages/storage/src/postgres.rs)
