+++
[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "writer-probe-follow-up"
title = "Writer probe follow-up"
status = "On hold"
reason = "The diagnostic writer candidate reduced anonymous RSS in both orders with matching write totals. Deployment memory attribution is still open."
revisit_when = "Repeat identical mixed work with the same history and write counts on a deployed-equivalent release build. Compare anonymous RSS and read and write latency."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "deployed-rss-and-pool"
title = "Deployed RSS and pool"
status = "On hold"
reason = "Process and cgroup observations show anonymous growth. The deployed readings do not identify its owners."
revisit_when = "Collect matched process ages, private anonymous memory, and isolated owner-release measurements before making a deployment estimate."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "load-and-allocator-retention"
title = "Load and allocator retention"
status = "On hold"
reason = "A smaller glibc trim threshold reduced retained memory within the observed default read-p95 range. Writer history reuse also reduced retained memory in a separate screen."
revisit_when = "Repeat paired mixed work on the same revision and report warm, peak and idle anonymous RSS together with p50 and p95."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "history-overlap-and-residency"
title = "History overlap and residency"
status = "On hold"
reason = "Cold overlap increased peak RSS and rereads. The same-size warmed cohort did far less additional allocation."
revisit_when = "Pair cold and warm arms and measure writer and pool acquisition independently from decoding."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "reconnect-and-history-owners"
title = "Reconnect and history owners"
status = "On hold"
reason = "Releasing warmed history and then trimming removed approximately 81 MiB in the first fixture. Reconnect overlap must be controlled in any deployment forecast."
revisit_when = "Observe the same deployed revision for multiple days and pair an isolated reconnect under the same load."

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "memory"
anchor = "retained-state-and-agent-cost"
title = "Retained state and agent cost"
status = "On hold"
reason = "The probes quantify selected allocations and agent input. They leave the overall deployment-memory attribution open."
revisit_when = "Compare identical workflow inputs and report RSS separately from allocated bytes, socket traffic, and retained database bytes."
+++

# Historical Server memory trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Deployed RSS and pool

The Linux release fixture at `01035c36` used 8 Teams, 4,108 warmed Events, and a
batch of 800 offers. Increasing SQLx pool connections from 2 to 10 moved RSS from
25.62–26.26 to 25.76–26.40 MiB; the trial peak was 36.26 MiB. In separate
read-only deployment observations, Docker usage was 454.9 MiB and process
anonymous RSS was 453.40 MiB. After a subsequent replacement, anonymous charge
was 417.98 MiB, with 24 KiB file charge and 10 of 13 established TCP connections
using remote port 5432. The later revision series measured anonymous ranges of
401.99–538.64 MiB (34 samples, `4ed5798d`) and 254.80–417.49 MiB (10 samples,
`b500d6c5`) over different process ages. The 502.99 MiB reading at `e96815b5` had
no owner attribution. Source `05981e623`, `65e2e1482`, `cd8b3e03f` through
`f66c35253`.

**Decision.** Process and cgroup observations show anonymous growth. The deployed
readings do not identify its owners.

**Revisit.** Collect matched process ages, private anonymous memory, and isolated
owner-release measurements before making a deployment estimate.

## Load and allocator retention

At `5d7fa58a`, the 29-Team Linux/PostgreSQL 19 fixture had 93,256 Events (20
Teams ended). Two default full-Team replay runs retained 515.8–550.3 MiB
anonymous RSS after work and 15 seconds idle, including 324.9–359.5 MiB free
arena blocks. Two rename writer-reuse runs retained 309.2–315.1 MiB, including
118.5–124.4 MiB free blocks. These are isolated attribution runs. In the
allocator comparison, the 128 KiB trim threshold gave p95 33–55 ms against
default 33–58 ms; one arena retained 330–333 MiB but p95 rose to 107–120 ms. Two
arenas retained 480–486 MiB. Periodic trim had p95 46–69 ms and peak anonymous
RSS 490–513 MiB; the longest sampled trim was about 21 ms. The source
`add124633`, `be521a7b6`, `6dc233466` retains conditions, including the stopped
fixture and alternative allocators. Main archive SHA-256
`95a9a84e72ec906098a349b5ef33ce2712da39523d557bfc42c25e02fe0d97c2`.

**Decision.** A smaller glibc trim threshold reduced retained memory within the
observed default read-p95 range. Writer history reuse also reduced retained
memory in a separate screen.

**Revisit.** Repeat paired mixed work on the same revision and report warm, peak
and idle anonymous RSS together with p50 and p95.

## History overlap and residency

In the historical live-memory fixture, sampled cold RSS peaked at 76.15 MiB (1
client) and 125.45 MiB (30), and intact-history trim left 60.45 and 61.45 MiB.
The four warmed arms gained under 3 MiB. A separate Linux crossover with default
glibc (`4ed5798d` and `b500d6c5`) showed paired reread-fix peak savings of
93.96–119.76 MiB and eliminated warm rereads. The single-slot follow-up stopped
without a qualifying sample. In a separate mixed fixture, status read p50/p95
changed from 418.14/498.47 ms (`4ed5798d`) to 28.63/39.63 ms (`b500d6c5`), 540
reads each; at least 500 ms occurred 18 and 0 times. The old tail was mostly pool
or writer acquisition. Source `c332af673` through `5a49b2b8e`, `e984dcd78`
through `b41461fad`.

**Decision.** Cold overlap increased peak RSS and rereads. The same-size warmed
cohort did far less additional allocation.

**Revisit.** Pair cold and warm arms and measure writer and pool acquisition
independently from decoding.

## Reconnect and history owners

The pinned `56e92251` fixture compared warm, handoff, disconnect, release-history
and pool-close phases. Two warm runs reached 135.09–139.61 MiB after 120
handoffs, and releasing history with trim freed 80.95–81.83 MiB. After pool close
with another trim a further 1.86–2.21 MiB was released. With a 92,289-Event
reconnect seed, paired overlap after two minutes added about 46,000 decoded rows
and 45.76–51.54 MiB anonymous RSS. The first pilot stopped after building and
yielded no timed samples; two qualified 13-seat pilot arms each recorded 18
handoffs. Source `a9a3cb7a5` through `69630ee45`.

**Decision.** Releasing warmed history and then trimming removed approximately 81
MiB in the first fixture. Reconnect overlap must be controlled in any deployment
forecast.

**Revisit.** Observe the same deployed revision for multiple days and pair an
isolated reconnect under the same load.

## Retained state and agent cost

The isolated five-minute macOS probe ended with 102.02 MiB live history
allocations. Compaction released 38.47 MiB of live allocations with a 0.09 MiB
immediate RSS change. The 37.56 MiB mapped-minus-live gap included potentially
nonresident mappings. The retained-state survey found reasons to keep unresolved
offer tracking with its subscription and remove terminal bookkeeping after it has
no role. Illustrative estimates for duplicate short fields and old diagnostic IDs
are excluded from measured RSS totals (`e63df9a9a` through `d4d5868f6`). The
agent baseline measured a 1,200-byte Message at 1,230 input bytes before the
provider envelope, a Result at 1,394 bytes, and a compact Task frame with a
100-byte body at 242 bytes before the envelope. The connected Worker moved 35,287
TCP bytes in roughly a minute. A warmed recipient added 2,911–2,915 PostgreSQL
tuple bytes through handoff. These figures were separate samples (`3551c2d6a`
through `e57a09556`).

**Decision.** The probes quantify selected allocations and agent input. They
leave the overall deployment-memory attribution open.

**Revisit.** Compare identical workflow inputs and report RSS separately from
allocated bytes, socket traffic, and retained database bytes.

## Writer probe follow-up

A separate diagnostic overlay on `5d7fa58a` compared the baseline
writer with history reuse for rename, notice retry and fenced reoffer.
Both orders retained 93,935 Events and the same recorded write counts.
Six focused checks failed on the instrumented baseline and passed on
the instrumented candidate. The baseline counted 5 decoded history rows
at rename, 9 at notice retry and 28 at Task reoffer. The count assertions
used SQLite and PostgreSQL.

In the Linux PostgreSQL fixture, anonymous RSS after the mixed workload
was 434,548 → 362,592 KiB (A/B) and 356,432 → 443,640 KiB (B/A).
These samples are separate from the earlier rename-only screen.
They describe the diagnostic build and its allocator, rather than a
deployed RSS attribution. Require matched history counts, write outcomes
and workload before applying this comparison to another product revision.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Writer baseline, mixed A | `3ee61001be0dbe43ca266b652f1bc50dc0422dd5be62fdc4a724653017b79dac` |
| Writer candidate, mixed A | `4e043bb9f7b2c84e4c8d4da07d5ab611802a44509aef9ab942f464bc0970e954` |
| Writer candidate, mixed B | `862ee48c22be569293eccc936d1df9c9d76815e4dd1adbe712e0a45ff6162c0a` |
| Writer baseline, mixed B | `c5c095dc652e4943c435d467f90ad20d093266a9a46c0f84196971a47dca1319` |
| Allocator samples | `0f8b58213805110fbaacfaa9b56f1c245effd1f738e6dbc33d44722344ea38c1` |
| Deployment-scale mixed fixture | `0d076605d85f2e6e2cbc899f2eaf22b576cd320ede815dbc1fa568dd71abc3fe` |
| Deployment inspection | `98e4c6cde1341fb56495a3793cd2a8de87e073f532f93a13854a4bc4b5d15937` |
| Non-history owners | `b66be9685e3333a372116361edab3e39e0ce9f8c3f65d1737420d4af11e13921` |
| Startup and reconnect study | `a75b05efc1d30e917d5be2d60def6aff14afa1117fb2243bf477ec77e533bbfe` |
| Analogous macOS allocation study | `90f19d05c9828dde5053c4322912345035b69af1c391d7c934930462c378b51f` |
| Residency baseline | `be4cf944084469dc41beaabdcc6c76cb188e09b2bca485bb0dee770427370c98` |
| Pool and writer tail | `c49b314fad6ae352dda4e31c50840b0869009c56644cd6026c88ca89da41483a` |
| Cold overlap arm | `a86f62cef4166f7bdc20f3dab85fe2bb7f035eaa329eca7fd214102e50d7adbc` |
