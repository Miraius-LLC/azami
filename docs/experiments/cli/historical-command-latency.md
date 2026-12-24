+++
[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "read-latency-before-and-after-nodelay"
title = "Read latency before and after NODELAY"
status = "On hold"
reason = "The isolated comparisons identified a transport interval and a separate history-size-dependent Member show cost."
revisit_when = "Measure the installed transport and the explicit and implicit forms on matched Team sizes."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "routine-cli-history-reuse"
title = "Routine CLI history reuse"
status = "On hold"
reason = "Five of six loaded commands cleared the recorded improvement threshold. Task list stayed inconclusive against A/A and a different loaded census could not finish."
revisit_when = "Repeat the six-command crossover under isolated load and preserve SQL and Event counts alongside latency."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "wall"
anchor = "writer-release-measurement-stop"
title = "Writer release measurement stop"
status = "Stopped"
reason = "Two first-arm attempts saw active compilers at the admission point. There were zero timed commands."
revisit_when = "Measure the release candidate again under the original quiet-host gate, and keep an A/A arm before comparing."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "release-boundary-diagnostics"
title = "Release boundary diagnostics"
status = "On hold"
reason = "Native pickup and restart were measurable. An unconfirmed close, an omitted Report wake and an injected queue drop dominated distinct slow cases."
revisit_when = "Repeat the affected routes independently with matched receipts and timeout classifications. Keep fixture capture separate from model attention."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "tls-and-cold-pool-pressure"
title = "TLS and cold pool pressure"
status = "On hold"
reason = "CPU offload helped a qualified cold-overlap cohort. Pool admission and a later connection-tail test limit what the result predicts."
revisit_when = "Measure the deployed build with the same cold readers and writer overlap. Separate handshake, pool entry, replay and writer acquisition."
+++

# Historical command latency and wait boundaries

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Read latency before and after NODELAY

The read-only deployment control used `cf52b469`. The isolated
HTTPS/PostgreSQL 19 socket comparison used `8be22407`. Member list p50/p95
was 62.09/166.84 ms (A), 61.67/161.34
ms (A2) and 22.67/328.36 ms (candidate). The approximately 40 ms median gain left
tails unqualified. The post-NODELAY phase probe at `01035c36` on 10,007 Events
gave Member show p50 36.44 ms (implicit Team) and 10.95 ms (explicit). Implicit
Prepare and Execute each loaded 10,007 rows. At seven Events the same p50s were
11.02 and 10.35 ms. Source `549476e94` and `a4621d22b`.

**Decision.** The isolated comparisons identified a transport interval and a
separate history-size-dependent Member show cost.

**Revisit.** Measure the installed transport and the explicit and implicit forms
on matched Team sizes.

## Routine CLI history reuse

The `a7c98f86` / `cd05ca72` historical crossover compared 16 samples per
revision, load and command. Loaded Team show p50/p95 went from 1,053.7/1,813.7 to
25.7/96.7 ms. Idle Task read went from 376.9/472.2 to 9.0/18.1 ms; idle Message
write improvements under 10 ms missed the floor. Three crossover starts
overlapped compilers and were excluded. The separate `1fd1986e`-to-`db3e7916`
census retained 176 idle invocations across 11 operations in its final idle arm.
It excluded three build-overlap arms and stopped another loaded arm after 13
foreground failures and three heartbeat deadlines (exit 137). Source `079aa6f04`
through `523d181c6`.

**Decision.** Five of six loaded commands cleared the recorded improvement
threshold. Task list stayed inconclusive against A/A and a different loaded
census could not finish.

**Revisit.** Repeat the six-command crossover under isolated load and preserve
SQL and Event counts alongside latency.

## Writer release measurement stop

The writer-release follow-up compared `a7c98f86` and `18819520`. Both
stop records give a 1/5/15-minute load average of 17.02/9.47/6.03. The follow-up
yields no performance estimate. Its original stop records are in the source
series ending at `523d181c6`.

**Decision.** Two first-arm attempts saw active compilers at the admission point.
There were zero timed commands.

**Revisit.** Measure the release candidate again under the original quiet-host
gate, and keep an A/A arm before comparing.

## Release boundary diagnostics

The historical `56e92251` fixtures used matched native capture. Across 12
unconfirmed notice cases, Team close p50/p95 were 5,037/5,077 ms. For 36 samples
per arm, Picker qualification p95 was 913.3 ms with 29 intentionally stalled
probes and 2.37 ms with 30 prompt resolutions. Six Server restarts returned Ready
in p50 28.8 ms and recovered the Task offer by p50 176.2 ms. In a separate
six-sample-per-route cohort, dropped Codex queue item to outcome was p50 2,985.7
ms and Report commit without wake to waiter output was 4,994.1 ms. Captured
Claude native pickup p50 was 71.8 ms. The Codex fixture used a simulated
responder and pickup p50 was 55.7 ms. The timestamped discovery and capture
boundaries differ between the two trials (`3a6b5373a`, `4bf152b9d`, `c8764b3d6`).

**Decision.** Native pickup and restart were measurable. An unconfirmed close, an
omitted Report wake and an injected queue drop dominated distinct slow cases.

**Revisit.** Repeat the affected routes independently with matched receipts and
timeout classifications. Keep fixture capture separate from model attention.

## TLS and cold pool pressure

The SQLite command extension at `285da01e` had ordinary forms under 61 ms.
Cancelled Task wait without Reports used its one-second budget (1,016.52 ms p50).
A separate anonymous HTTPS control reached 589 ms even inside the VM; a reused
connection removed that interval. On `8b8732fd`/`54b46c16`, cold-overlap TLS p95
went from 347.20–364.94 to 9.87 ms in the uncontaminated candidate. An
overlapping compilation run yielded 224.08 ms and was kept separate. Ten staged
cold reads delayed rename by about 0.52 seconds, mainly before locking. Later
cold TLS p95 296.07 ms missed the preregistered 178.27 ms target. In the final
pool-fix comparison each arm had two out of 60 cold handshakes over 100 ms; p95
differed by 2.10 ms within baseline variation (`f2f1cf307` through `16c41e249`).

**Decision.** CPU offload helped a qualified cold-overlap cohort. Pool admission
and a later connection-tail test limit what the result predicts.

**Revisit.** Measure the deployed build with the same cold readers and writer
overlap. Separate handshake, pool entry, replay and writer acquisition.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Loaded census stop (uncompressed) | `9abcc8199683f68334fdef112d726c844b400f568bb55698d86f46130fd98da5` |
| Release wait samples | `7c69075feabaca58c6a4197516f2cd9677b68fc72d95a3c2a709894384f73ce3` |
| CLI crossover summary | `f04313d9797556a3f178c28616dd88d83d2cbb325e0b3c3f2ef652f8d0209f7b` |
| Writer release stops | `363cb70e0426d1b907922eca9f1c99d6e2c4e1735a52c887e29f3350fafdf910` |
| Final admission comparison | `b1e1c25b197ff9f85c132b1c410eebd9537f9e8fd7bc04ad44840f27ca53327b` |
| Release route samples | `b618724919beb00605423a974df212f7591f51e7e764b2f8853a21fdede0d15c` |
