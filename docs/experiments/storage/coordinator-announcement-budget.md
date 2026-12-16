+++
date = "2026-12-16"
topic = "storage"
trial_kind = "diagnosis"
title = "Qualify coordinator announcement resource budgets"
status = "In progress"
reason = "Check the statement, writer hold, and response size targets at the supported audience limit."
revisit_when = "Repeat the traced sends after a change to audience resolution, Message persistence, or receipts."
+++

## Preregistration

Qualify the first implementation (`836f86cf`) and its review candidate
against the design targets of 512 SQL statements, 500 ms per writer
transaction, and 65,536 bytes per response. No timing improvement is
claimed. If the baseline cannot run the instrumented fixture without
changing its product code, record that limitation and assess the
candidate against the fixed targets only.

Use the PostgreSQL shared-entry CLI integration fixture on a disposable
database with a synthetic Worker and a fixed announcement body. Run a
two-Team cohort, then a 32-recipient cohort with long active histories
and 128 ended Teams for the same owner. The maximum cohort has a fresh
ordinary ledger writer running in a second pool during each send. Run
one warm-up followed by three samples per authority and cohort. Check
one connection and two application RPCs per send, exact audience size
for that authority, and the same recipient count on read-only lookup.

Count completed PostgreSQL statements, including transaction boundaries,
from server-side logging and exclude the separate fixture writer.
Report writer hold from acquisition of the PostgreSQL writer lock to
completion of COMMIT in the same backend. Capture the HTTP response
body lengths for both RPCs on sends and lookups. Do not infer wire size
from CLI JSON. Report ranges and any missed targets. Stop a cohort on
a fixture, SQL accounting, or outcome error and retain its output.

Use the debug integration test binary under the shared check queue,
record its revision and digest, the toolchain and host, and any
concurrent workloads. All connections use loopback.
