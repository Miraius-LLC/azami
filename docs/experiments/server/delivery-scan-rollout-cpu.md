+++
[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "cpu"
title = "Compare everyday Server CPU around the delivery history rollout"
status = "On hold"
reason = "Server VM CPU fell from 81% to 3.8–4.1% of one core with 167–186 delivery starts per hour after the rollout and 145 before. Other fixes shipped together and their shares are unmeasured."
revisit_when = "Repeat the same counters after at least one week of uptime on the same build, and compare CPU and rows returned against the three samples taken after the rollout."
anchor = "everyday-rollout"

[[trials]]
date = "2026-12-28"
topic = "server"
trial_kind = "io"
title = "Reproduce idle full-history reads with settled deliveries"
status = "On hold"
reason = "Settled registrations drove 63 full-history reads in 20 seconds on a 30,000-Event Team and none ran without them. Only the baseline was measured."
revisit_when = "Run the same four cohorts on a build that reuses committed history and compare full-history reads and database traffic."
anchor = "isolated-idle-census"
+++

# Server CPU around the delivery history rollout

Delivery sweeps used to restore a Team's whole history even when its
deliveries had settled. `f84a448e1` keeps committed history and reads only
new Events. The [paired Storage trial](../storage/delivery-shared-history-cost.md)
holds the evidence for adopting it. This record covers the deployment that
Azami's maintainers use every day.

## Preregistration

Take the same read-only counters before and after the rollout: Server VM CPU,
database CPU, rows returned, commits, updates to direct deliveries, delivery
starts, and warnings. Wait at least 60 minutes after the last component is
replaced, then take three samples. No numeric adoption threshold was set.
The change had already been adopted from the paired trial.

## Conditions

- The target is `f84a448e1:packages/storage/src/ledger/recovery.rs:157`, reached
  from each Worker's delivery subscription.
- The previous Server was `4cde0b3f6cdd526e8b5decd8c05fec9f90ea81be` and the
  new Server is `0928495f2bf5ce6e7ef8a9a6c8499c3707650b6e`. Both are
  development builds of v0.0.3. Workers and CLIs were replaced in the same
  rollout.
- The same Server VM, PostgreSQL 19 database, and Ledger served both builds.
  The Ledger kept growing with daily use. The Server and the database ran as
  separate guests on one shared virtualization host.
- The database counters are differences over about 60 seconds. Rows returned
  is PostgreSQL's `tup_returned` for the whole database, including index
  entries. CPU is the mean of the latest five one-minute samples, where 100%
  is one core. Delivery starts and warnings cover the preceding 60 minutes.
- The workload was ordinary use. CPU affinity and guest limits were unrecorded.

<a id="everyday-rollout"></a>

## Results

| Measure | Before, 09:25 | After, 11:30 | After, 11:41 | After, 11:52 |
| --- | ---: | ---: | ---: | ---: |
| Server VM CPU, % of one core | 81 | 4.1 | 4.0 | 3.8 |
| Database CPU, % of one core | 26.7 | 6.5 | 6.5 | 6.6 |
| Rows returned per second | 543,351 | 153,798 | 159,098 | 153,506 |
| Commits per second | 28.7 | 25.8 | 29.7 | 25.5 |
| Direct delivery updates per second | 1.82 | 0.20 | 0.21 | 0.11 |
| Delivery starts in 60 minutes | 145 | 186 | 174 | 167 |
| Warnings in 60 minutes | 0 | 0 | 0 | 0 |
| Host load, one minute | 18.60 | 1.75 | 6.48 | 16.19 |

An earlier sample of the previous build on 2026-12-29 at 14:27 showed Server
VM CPU of 111.2%, database CPU of 38.9%, 356,674 rows per second, and 18
warnings. The one-minute host load was 36.24 and the Server had been up for
about an hour. All five samples are in the
[measurements](delivery-scan-rollout-cpu.tsv) (SHA-256
`6d807013595460be8933bee8b441197f3d50d075be8dc842ce0a3a8d4c74efe0`),
with the SHA-256 of each original. The originals and Server logs contain
deployment details. Contact the maintainers with those checksums for access.

### What the samples support

- Two samples of the previous build and three of the new one are well apart
  on CPU. The third new sample stayed at 3.8% with a host load close to the
  sample taken just before the rollout.
- The rollout also changed notice eligibility, observation replies, dispatch,
  and window loss notices. `99e212586` reuses history for those notices and has
  behavior tests without timing. The share of each change is unmeasured.
- The three later samples span 22 minutes, and their 60-minute windows overlap.
  The Server had been up for two hours or less, compared with 20 hours before
  the rollout. Behavior after long uptime or further Ledger growth is
  unmeasured.
- The comparison is between two development builds. v0.0.2 was not measured.
- The sizes depend on this Ledger, its settled deliveries, and the host.

<a id="isolated-idle-census"></a>

## Isolated idle census

This earlier diagnosis reproduced the reads without the deployment. It ran
`2a69f579c` on a shared Linux development host with a disposable PostgreSQL
19.0 database over loopback with SCRAM. Four Worker protocol peers stayed connected
and idle for about 20 seconds. Where registrations were present, each Node
had 24 settled deliveries and four cancellation notices. Each cohort ran
once, without A/A or load control.

| Events | Settled registrations | Task waits | Database traffic (MB/s) | Full-history reads, delivery + cancellation | Commits per second |
| ---: | --- | ---: | ---: | ---: | ---: |
| 30,000 | None | 0 | 0.0018 | 0 + 0 | 21.1 |
| 30,000 | Present | 0 | 32.55 | 41 + 22 | 13.9 |
| 30,000 | Present | 13 | 31.92 | 42 + 21 | 15.0 |
| 12,000 | Present | 13 | 19.59 | 65 + 32 | 21.2 |

Traffic is the change in acknowledged TCP bytes. Adding waits left the number
of full-history reads unchanged. A Server-only control exited 101 because its
seed used an earlier window ID, so that cohort is unmeasured. The original
analysis has SHA-256
`84320bf2f7b996fc034435d77fb180ce5b8ce321d14e330e9e289a38fc68db35`
and is available from the maintainers. The new build was not run on this
fixture.

## Decision

Keep the shared history adopted by the paired trial. The rollout shows a much
lighter Server under ordinary use and does not isolate one cause. When quoting
the result, describe it as the everyday Server before and after a rollout of
development builds, and keep the limits above with it.

## Revisit conditions

Take the same counters after at least a week on one build. A claim that load
stays flat as the Ledger grows needs that later sample. Attributing the change
to one commit needs the four-cohort census on matched builds.
