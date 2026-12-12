+++
date = "2026-12-11"
area = "Server and Workers"
title = "Shorten the request drain during server replacement"
status = "Adopted"
experiment = "Compare graceful replacement with and without a live Worker subscription on SQLite and PostgreSQL 19, before shutdown explicitly closed Delivery subscriptions."
result = "With an open subscription, median signal-to-readiness fell from 9055 to 2064 ms on SQLite and from 9197 to 2102 ms on PostgreSQL 19.0, with two samples per condition and database."
reason = "The open API subscription consumed the previous nine-second grace. Two seconds cleared the paired acceptance threshold, and Delivery, Receipt, and Report recovery checks passed on both databases. The experiment records the initial PostgreSQL Report timeout."
details = "[Server replacement drain measurements](../server/server-replacement-drain.md)"
topic = "server"
trial_kind = "latency"
+++

The measurements preceded explicit Delivery subscription closure at shutdown.
The server now closes those subscriptions when shutdown begins, as described
in the [central server deployment design](../../../openspec/changes/define-central-server-deployment/design.md).
The two-second request drain remains the upper limit for in-flight requests.
The historical comparison describes the earlier subscription behavior.

## Trial evidence

The [trial record](../server/server-replacement-drain.md#trial-record)
provides the code and fixture lines, A/B build revisions, machine
conditions, paired results, and log digests for this adoption. The
subsequent subscription-close change `c59a8b75` is outside those
cohorts. The separate PostgreSQL Report verification timeout and
fresh retry are recorded with their own digests.
