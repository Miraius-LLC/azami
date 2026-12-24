+++
[[trials]]
date = "2026-12-21"
topic = "check"
trial_kind = "size"
anchor = "release-module-splits"
title = "Release module splits"
status = "Adopted"
reason = "Each measured split had a release file-size change below 1% with the original behavioral tests preserved."

[[trials]]
date = "2026-12-21"
topic = "check"
trial_kind = "ci-time"
anchor = "sqlx-facade-and-migration-macros"
title = "SQLx facade and migration macros"
status = "On hold"
reason = "The derive-only variant could not expand embedded migrations. The direct macro variant compiled both backends without clearing the timing threshold."
revisit_when = "Recheck if the upstream feature gates change. For a generic code trial, isolate one emitted family and compare matched builds."
+++

# Historical build and release cost trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Release module splits

Source `faa9bc948` compared sequential locked release builds. Ledger encoding and
Task preparation (`56e92251` → `ed5380ac`) changed by −1,312 bytes; split
Formation entry (`ed5380ac` → `7c48a451`) by +944; CLI failure presentation
(`7c48a451` → `306e6e49`) by +112. All three had zero summed stripped segment
change. Message presentation (`09a4d571` → `ab580c2c`) changed by −230,592 bytes,
including −212,992 in segments. A/A rebuilt the original after the candidate
series.

**Decision.** Each measured split had a release file-size change below 1% with
the original behavioral tests preserved.

## SQLx facade and migration macros

At `56e92251`, the derive-only preflight stopped at --locked and then both
sqlx::migrate expansions failed with E0433. Its partial 50.62 seconds and 405
units are excluded. Direct migration macros compiled correctly; the paired A2/C1
wall times were 78.66/85.56 seconds and C2/A3 80.51/100.96. A read-only binary
probe overlapped part of A3. Baseline Server/CLI retained generic symbol counts
did not change in the direct variant; the Mach-O text section was 41,926,632
bytes for A and 41,697,832 for C. None of these build arms ran DB tests. Sources
`e5dc633ec` and `62a6ff9e5`; original timing archive SHA-256
`76b952bdc4f9298aef893aad4efa35f39bd39cf5ed3b936a338a4eb29083f9ae`.

**Decision.** The derive-only variant could not expand embedded migrations. The
direct macro variant compiled both backends without clearing the timing
threshold.

**Revisit.** Recheck if the upstream feature gates change. For a generic code
trial, isolate one emitted family and compare matched builds.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Release build sizing | `b7d46a7d4cfd60bed58d27bf724991a7feaabe2ce757c223ee37b1a4785c3c22` |
| SQLx build samples | `6b25e632b19931d8f938062d83def9e12ba0678ab1d885e60e466284d8c44f5c` |
