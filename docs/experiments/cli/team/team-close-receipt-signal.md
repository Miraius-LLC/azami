+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Wake Team close when a notice receipt commits"
status = "On hold"
reason = "The controlled comparison has not run."
revisit_when = "Run the same EndRun command and verify equal receipt and close outcomes on both revisions."
+++

# Team close receipt signal

## Preregistration

Compare the polling baseline at `f0ca1c9a` and the receipt-driven candidate
on isolated PostgreSQL 19. Use the same EndRun entry, single-recipient
fixture, direct-capable subscription and five-second wait on both revisions.
Run 20 samples per revision and condition, in alternating blocks of five.
The three conditions are a matching handoff, no handoff, and disconnect
before handoff. Record median and nearest-rank p95 for elapsed milliseconds
and database exchanges separately. Check the exact confirmation result
and one End Event. Require fewer status reads without changing which
recipient is confirmed or shortening the maximum handoff wait. Report
timings as descriptive when the sample spread overlaps.

The earlier [Team close experiment](../../server/team-close-notice-wait.md)
compared eligibility with and without a subscription. This trial keeps
the eligibility rule and compares the waiting mechanism.
