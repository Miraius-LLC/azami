+++
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Skip ended Teams and share replay in the active directory"
status = "On hold"
reason = "The paired SQLite and PostgreSQL directory trial is planned."
revisit_when = "Compare prepared Member directory reads on the same 29-Team Ledger under the shared queue."
+++

# Skip ended Teams and share replay in the active directory

## Preregistration

Compare the Storage part of one Member's prepared directory request in
three arms: the original two-pass path, SQL exclusion of ended Teams,
and SQL exclusion with the joined Execute replay. Preserve the complete
active seat set and the directory rows supplied to application authorization.
The existing server tests cover visibility, stale proofs and page tokens.

The primary measure is the count of Event rows returned by history queries
in Prepare and Execute. Count the rows actually decoded, separately from
any rows inspected inside the database or non-Event rows. Measure wall
time for each Storage operation with a monotonic clock, then sum per pair.
Require fewer Event rows on both backends with identical active placements
and visible Team IDs. Treat a timing effect as inconclusive unless the
median paired change exceeds the largest absolute A/A difference.

Use the ignored `directory_trial` Storage tests with one disposable Ledger
per backend and a common unoptimized test binary. The original reads are
implemented in the fixture using the queries and order from `9c5aa6d6`.
The SQL-only arm uses the reading pattern of `9836b9bb`. The last arm
calls the production Storage entry point from `d4fe9396`. The fixture
preserves Event counts, ended flags and Delivery proportions per Team
from the observed distribution, with replacement IDs and payloads.
Use 29 Teams totaling 71,091 Events, up to 30,639 per Team, with 52,842
Delivery Events and 20 ended Teams. Two active seats and one ended seat
share the test binding. All reads use warm connection pools. Run
`cargo test --locked -p azami-storage --lib directory_trial -- --ignored
--nocapture --test-threads=1`, passing the isolated PostgreSQL URL in
`AZAMI_TEST_POSTGRES_URL` and `AZAMI_TEST_POSTGRES_DISPOSABLE=1`.

Warm each arm once, take five baseline A/A pairs, then ten alternating
A/B pairs per candidate on each backend. Run samples sequentially in a
shared queue slot, with no other work started by the trial. Record the
load and any other activity. A failed fixture, row count or output check
stops its series. Keep the logs of stopped series and reruns.
