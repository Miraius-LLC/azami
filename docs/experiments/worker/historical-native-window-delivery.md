+++
[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
anchor = "dedicated-app-server-comparison"
title = "Dedicated App Server comparison"
status = "On hold"
reason = "Dedicated listeners isolated failures and preserved same-turn steer, at a cost of 402.836–422.444 MiB in the 28-window fixture."
revisit_when = "Repeat the 28-window memory and same-turn delivery controls with protected per-window endpoint discovery and tested abnormal launcher exit."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
anchor = "embedded-hook-and-shared-seat"
title = "Embedded hook and shared seat"
status = "On hold"
reason = "PostToolUse local pull changed the body role and left lost replies unsettled. Shared Codex saved memory in the fixture but did not establish seat authority."
revisit_when = "Require user-role delivery, verified window and conversation, and a known disposition when the reply is lost."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "diagnosis"
anchor = "claude-background-seat"
title = "Claude background seat"
status = "Unverified"
reason = "The recorded observations distinguish a preserved seat from a provider continuation. Temporary originals were removed, so the observations cannot independently qualify a product change."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
anchor = "dedicated-codex-launch-follow-up"
title = "Dedicated Codex launch follow-up"
status = "Adopted"
reason = "The historical candidate kept the opt-in route, with a smaller owner footprint and an observation-driven first offer. The normal profile route remained available."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "diagnosis"
anchor = "dedicated-route-and-job-control"
title = "Dedicated route and job control"
status = "On hold"
reason = "The tested local route used a fresh seat after socket replacement. Displayed-thread ambiguity after a switch remained open."
revisit_when = "Recheck real normal and dedicated routes on the supported provider release, including stop and resume without moving seat authority."

[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
anchor = "displayed-title-and-tui-relay"
title = "Displayed title and TUI relay"
status = "On hold"
reason = "A title tracked sampled switches but displayed shortened data. A relay could start an undisplayed temporary thread. Neither established the delivery target."
revisit_when = "Look for a provider-supported displayed-thread identity and reproduce the switch and background controls before changing delivery."
+++

# Historical native window delivery trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Embedded hook and shared seat

The embedded Codex hook comparison used 16 matched pairs. Tool completion to next
request had p50 12.444 ms for the existing prompt hook and 19.292 ms for empty
local pull, with within-pair p50 addition 6.739 ms. PostToolUse delivered
developer-role context. A separate shared seat fixture saved 24.219 and 19.469
MiB in two four-window pairs, and 541.772 MiB in one 28-window pair. The negative
control showed that displayed and tool identifiers alone did not establish the
matching seat. The historical prototypes at `b65289c5e` and `588204c81` do not
replace native steer.

**Decision.** PostToolUse local pull changed the body role and left lost replies
unsettled. Shared Codex saved memory in the fixture but did not establish seat
authority.

**Revisit.** Require user-role delivery, verified window and conversation, and a
known disposition when the reply is lost.

## Claude background seat

At `4ed5798d`, both Azami baselines delivered one foreground Message and Task.
Backgrounding A created B with a new session and process; the seat stayed at A. B
got neither pending body. A later C on the original terminal got the pending
Message once, and no Task. Two standalone runs verified the B socket peer and one
marker at B, zero at C; attaching retained the same listener and foreground
resume kept B's ID. A plain fork could emit the same source label as
backgrounding. Preliminary attempts stopped at a missing directory or PTY, a
misplaced socket assumption, or resume before stop had settled. The normalized
source is `c08045a21`; the original transcripts and logs were removed.

**Decision.** The recorded observations distinguish a preserved seat from a
provider continuation. Temporary originals were removed, so the observations
cannot independently qualify a product change.

## Dedicated Codex launch follow-up

The [first launcher record](codex-window-launch.md) preceded a macOS comparison
at `57dee6df`, `16569de2`, and `5ed718dc`. Two launches each showed summed Azami
owner and guardian RSS falling from 12.642–12.782 to 6.438–6.454 MiB after
re-exec. Dedicated first idle Messages took 5,016.078/4,927.795 ms at baseline
and 296.024/435.002 ms with the seating wake. On Linux each revision ran once
without controlled CPU placement. First idle was 4,869.661 → 387.506 ms; busy
produced one input in the original turn after 804.676 ms with a 500 ms tool hold;
interruption reached the model after 696.709 ms and one interrupted item remained
after resume. Exit 0 for both. One earlier Linux attempt stopped before the
replacement listener was published. Sources `04f1caf18` and `23a7a4c0b`.

**Decision.** The historical candidate kept the opt-in route, with a smaller
owner footprint and an observation-driven first offer. The normal profile route
remained available.

## Dedicated route and job control

Sources `a46f2bf4f` and `3cd81a412` distinguish the lookup hint (named socket
path plus terminal ID) from the observed window identity (socket incarnation).
After recreating a disposable relay in front of real Herdr on macOS, a freshly
verified seat got one input via the surviving dedicated listener; the old window
identity was not reused. On Linux and macOS, TUI-only and full-group SIGSTOP
restored the shell, fg resumed the same job, and exit removed the listener. A
separate owner-death case while suspended removed the children and listener
directory. Ordinary profile readiness is required before reconciliation occupies
the per-window queue. The public loaded-thread list did not prove which thread
the TUI displayed.

**Decision.** The tested local route used a fresh seat after socket replacement.
Displayed-thread ambiguity after a switch remained open.

**Revisit.** Recheck real normal and dedicated routes on the supported provider
release, including stop and resume without moving seat authority.

## Displayed title and TUI relay

At `3cd81a41` and the historical comparison build `e2916c2e`, three /new title
samples took 28.83, 26.37 and 26.19 ms before a user prompt. One actual Worker
attempt gave non-handoff and did not reproduce input to the old thread.
Preliminary attempts stopped at launcher or observation setup. The relay probe at
`3cd81a41` held a recognized request up to 75 ms; in the final sample the old
title acknowledged at 14.860 ms and thread/start waited 66.813 ms. A
same-connection temporary thread did not become displayed. Fixture attempts also
stopped on process inspection, an absent title after restart, and a background
control without the expected foreground signal. Sources `70a97636b`, `a63c935c5`.

**Decision.** A title tracked sampled switches but displayed shortened data. A
relay could start an undisplayed temporary thread. Neither established the
delivery target.

**Revisit.** Look for a provider-supported displayed-thread identity and
reproduce the switch and background controls before changing delivery.

## Dedicated App Server comparison

The uncommitted follow-up to `588204c81` ran 28 Codex windows per cohort
on Apple Silicon macOS 27.3. The same binary completed one mock turn per
window and each cohort had three process-tree readings. In run order,
median physical footprint was 1,277.503 MiB (embedded A), 1,699.947 MiB
(dedicated), 758.528 MiB (shared), and 1,297.111 MiB (embedded B).
Dedicated added 402.836–422.444 MiB relative to the embedded medians.
The two embedded medians differed by 19.608 MiB. Co-resident load was
uncontrolled, and the figures exclude Herdr and the mock model.

In the separate two-window fixture all six steers reached the original
turn, and restarting the failed window restored its thread without
interrupting the other window. In a one-sample-per-route PTY control,
steer reached the same turn at 520.123 ms and queue reached the next turn
at 1,223.516 ms. Tool and model holds were staged. Earlier attempts
stopped on listener selection, a too-early prompt after resume, or harness
assertions and cleanup. The follow-up supported isolation at a measured
memory cost and left protected endpoint discovery and abnormal exit
open. Compare the same 28-window topology and same-turn input once both
conditions can be qualified. This was a provider fixture and did not time
end-to-end Azami delivery.

The [37 selected original observations](codex-dedicated-seat-samples.jsonl)
have SHA-256
`4b3c71f438c660b19f0c1b060bf37e6c39e03540559a4d82326b4dc7991fe4c3`.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Dedicated/embedded/shared cohorts | `2e401c939805a9fa9250828d1e534521276d561f8d589e1e6390f1728b03ac09` |
| Dedicated two-window control | `b7db6499a8cf1fd2ec2d82900b61edcbc429b8e67191805017ccc9efad4ad3d1` |
| Dedicated PTY steer and queue | `acfa77ac75b757295bff26fd3186f818a7a77d21ec0c0ce3d3b1582d76e31ad` |
| Local pull pairs | `c089e1444a2bfdaaf25dbe3788617ecb2d5d03ba5d2abf31566726fc8508121c` |
| Shared seat pairs | `431dd7c9608a162c7b3f930a9754a99ec83a5cfa5c212f736ec80d2c4bff0d60` |
| Displayed title switch samples | `5885440f620ac0cbc1675c67fa0fa44901a17a6946dfc16318a75d41edb65824` |
| TUI relay trace | `31cfac19f0f482550682298818ad798c11a24252260f0b33af47a9779f8c7035` |
| Dedicated launch journals | `d216e3b2668ffd89ce034042a709fcd20392689d1a1d1ba56ba48f4e2cc52040` |
