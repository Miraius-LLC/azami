+++
date = "2026-12-11"
area = "Server and Workers"
title = "Shorten the request drain during server replacement"
status = "Adopted"
experiment = "Compare graceful replacement with and without a live Worker subscription using SQLite and PostgreSQL 19."
result = "With an open subscription, median signal-to-readiness fell from 9055 to 2064 ms on SQLite and from 9197 to 2102 ms on PostgreSQL 19.0, with two samples per condition and database."
reason = "The open API subscription consumed the previous nine-second grace. Two seconds cleared the paired acceptance threshold, and Delivery, Receipt, and Report recovery checks passed on both databases. The experiment records the initial PostgreSQL Report timeout."
details = "../server/server-replacement-drain.md"
+++

Revisit the two-second grace when the server explicitly closes long-lived
Worker streams at shutdown, as planned in the
[central server deployment design](../../../openspec/changes/define-central-server-deployment/design.md).
