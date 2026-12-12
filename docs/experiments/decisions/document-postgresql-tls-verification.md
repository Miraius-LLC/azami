+++
date = "2026-12-12"
area = "Server"
title = "Decline a mandatory verify-full default for remote PostgreSQL"
status = "Declined"
experiment = "Review the PostgreSQL TLS default and the configuration requirements for deployments that connect to a separate database host."
result = "The deployment guide documents an explicit sslmode=verify-full connection URL, the server certificate name, and sslrootcert for the trusted CA. Startup retains the existing SQLx behavior. Performance was not measured."
reason = "Requiring verification at startup would prevent existing deployments without the matching CA and certificate name from starting. Document explicit verification for remote deployments."
details = "[PostgreSQL deployment guide](../../operations/server.md#start-with-postgresql)"
+++
