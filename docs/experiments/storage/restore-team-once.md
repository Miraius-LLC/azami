+++
date = "2026-12-16"
topic = "storage"
trial_kind = "cpu"
title = "Reuse one Team restoration per delivery candidate page"
status = "Adopted"
reason = "The same snapshot under three idle Workers used 9–11 MiB/s after page-local restoration, down from 141–251 MiB/s."
+++

# One Team restoration per delivery candidate page

## Preregistration

Use the [idle-history fixture](idle-history-reads.md), pinned baseline
`df164d9f`, and release builds with the same numerical probes. Keep
11,700 Events, three Worker streams and the same observation window.
Compare a 24-registration cell and a 64-registration cell, each with
four cancellation notices per Node. Run baseline then candidate for the
24-registration cell. Run baseline, candidate, candidate, baseline for
the dense cell. Use fresh disposable PostgreSQL 19 databases. Time ten
serial `team show` calls per cell after the 36-second idle window, keeping
Task list as the same alternating foreground control. Preserve raw
measurements, failure outcomes and SHA-256.

A candidate must load each distinct Team once per page for both scans
while preserving registration order, eligibility and fresh-read
behavior across snapshots. Use history reads, ingress and process CPU
for comparison. Report median and max foreground latency without
inferring a production percentile from ten calls. Observe residual
queries and estimate larger histories from the existing doubling
fixture. Terminal-result SQL filtering, polling frequency, and other
delivery scans are outside this change.

## Conditions

The baseline product revision is already an ancestor of the research
commit `82d5f993`. Merging the pinned `df164d9f` therefore reported
up to date. The candidate uses the same fixture and numerical probes
against an isolated source archive and fresh PostgreSQL 19 databases
on a shared macOS host. The relay counts PostgreSQL-to-Server payload;
the process CPU includes the test runtime and synthetic clients but
excludes PostgreSQL and the relay.

Within a page the storage adapter visits registrations in their
original sequence and keeps the first restoration result for each
Team, including an unreadable result. The map is local to that
snapshot. The next page and any later reservation or mutation still
read their own current state. The number of retained projections is
bounded by the existing 32-row candidate page.

The shared [page restoration helper](../../../packages/storage/src/ledger.rs#L4269)
is used by
[deferred recovery](../../../packages/storage/src/ledger/recovery.rs#L84)
and
[cancellation discovery](../../../packages/storage/src/ledger/cancellation.rs#L110).
Each caller creates its map inside the existing read transaction.
It keeps the query's registration order and applies the same
eligibility check to each candidate instead of rearranging candidates
by Team.

In the mixed-page regression the registration order is A, B, A.
Before the change both scans restored three histories and the test
expected two. After the change both meet that count and preserve the
ordered candidates. The same test closes one Team and defers a
cancellation notice after the previous page, then checks the new
snapshot and confirms cancelled Tasks do not appear in deferred
recovery. Existing cancellation and deferred recovery tests exercise
reservation, ordering across pages, and successor recovery once.

Storage and Server unit tests passed (132 executed), as did the
dedicated PostgreSQL deferred-capacity recovery test, formatting and
Storage Clippy. The CLI benchmark uses both correctly built release
test binaries. There is no OpenSpec policy change because the
authorization boundary and observable behavior stay the same.

## Results

The [evidence](fixtures/idle-history/page-reuse-evidence/) preserves the
raw output, executable and overlay hashes, load measurements and
per-loop counts for all six cells. All cells finished without an offer
on the idle streams and all foreground commands succeeded. At cell
starts the one-minute load ranged from 12.62 to 27.85. The dense ABBA
comparison brackets the lower-load candidate runs with both baseline
runs. The lighter AB cohort has one pair.

| Registrations per Node | Arm | DB ingress MiB/s | Fixture CPU ms/s | Logged SQL/s | Team status median / max ms | Task list median / max ms |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 24 | Baseline A1 | 141.102 | 564.136 | 59.245 | 104.1 / 459.3 | 66.3 / 404.9 |
| 24 | Candidate B1 | 9.051 | 46.134 | 25.053 | 51.9 / 84.1 | 48.9 / 84.3 |
| 64 | Baseline A1 | 250.609 | 747.404 | 89.772 | 92.4 / 436.2 | 97.9 / 497.4 |
| 64 | Candidate B1 | 11.109 | 55.300 | 26.581 | 54.8 / 74.6 | 51.2 / 68.8 |
| 64 | Candidate B2 | 11.004 | 52.184 | 26.664 | 63.3 / 76.2 | 58.0 / 76.1 |
| 64 | Baseline A2 | 212.703 | 780.917 | 76.661 | 68.2 / 1,034.0 | 59.4 / 1,004.1 |

At 24 registrations, deferred restores went from 34.00 to 1.50/s and
cancellation restores from 3.67 to 0.92/s. Dense deferred restores
went from 53.08–62.91/s to approximately 2/s and cancellation from
3.33–3.56/s to about 0.94/s. The measured differences are per second,
including empty page visits. Tests separately verify the count per
nonempty page.

DB ingress fell by 93.6% in the lighter cell and by at least 94.8%
across the dense cells. Process CPU fell by 91.8% and at least 92.6%,
respectively. Foreground medians and maxima fell in these runs. The
ten-call cohorts and varying host load limit what these measurements
can say about production tail latency.

## Decision

Adopt the page-local restoration in the two scans. Product Rust is
27 lines added and 5 removed. Approximately 25–27 SQL statements per
second remain, including polling and lease maintenance. The remaining
9–11 MiB/s is mostly the history restoration on each nonempty page.
Current terminal registration filtering is unchanged.

The changed crate and affected Server checks passed as recorded above.
The document and index checks and evidence hash verification passed.
The workspace-wide check was outside this run.

## Revisit conditions

Measure residual terminal pages before adding a SQL predicate. Increase
Team history and the number of distinct Teams per page independently.
For 23,400 Events and the same number of Teams per page, the previous
trial measured 2.00 times as many DataRow bytes per history restoration.
At the observed optimized cadence, the same traffic would therefore
be roughly 18–22 MiB/s. Larger restores can slow the scan, so this is
a fixed-cadence estimate rather than a measured rate. A page with a
different Team for every candidate still requires one restoration per
candidate. The loop's page, cursor and trigger policy is unchanged.
