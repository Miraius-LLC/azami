+++
date = "2027-01-01"
topic = "worker"
trial_kind = "latency"
title = "Run the macOS Worker service without launchd throttling"
status = "Adopted"
reason = "Under 40 busy processes, throttled lookups were refused 548 of 570 times and unthrottled lookups 0 of 1,538 times."
anchor = "preregistration"
+++

## Preregistration

Commands on a busy Mac were refused because the Worker could not verify the
calling window. Two causes are possible. Either the periodic sweep withheld
the conversation, which empties the correspondence for that window, or the
fresh read for the request did not finish within its two-second budget.

The installed LaunchAgent sets no `ProcessType`. launchd then throttles the
job, which runs at priority 20 while commands and builds run at 31. Test
whether the `Interactive` type removes the refusals. Change only that type.
Keep the budgets, retries, identity checks, and read sequence unchanged. The
targets are `apps/azami/src/worker_service.rs:440` and
`apps/worker/src/claude/mod.rs:246`.

Adopt the type if it at least halves the proportion of refused lookups at a
fixed load with one caller and with nine concurrent callers, and if every
accepted answer names the requested window and conversation. Classify each
refusal by cause. Stop after one run of each load. Each run adds load for about
45 seconds on a shared machine.

## Conditions

- Baseline: `9410b2b71547`. Candidate: `d8d3a3b44774242557312f8237379ecc8bf22c06`.
  Both sides run the same debug test executable,
  SHA-256 `1b30d47f050253f98befbf0ce171c84d54b8bf41ff982bbd9b0615ec0562cc8a`.
  It adds logging and an ignored test that builds the Worker's own host,
  sweeps the live terminal, and repeats the lookup that a command makes.
  The instrumentation stays outside the repository.
- Apple M1 Max, 10 cores, 64 GiB, macOS 27.3, Rust 1.101.0. The terminal holds
  13 windows. Other agents work on the machine throughout.
- Register two temporary LaunchAgents that differ only in `ProcessType`
  (`Standard`, which equals the unset default, and `Interactive`). Run both at
  the same time so that each side sees the same load. Start them seven seconds
  before adding 40 busy processes.
- Count one sample per lookup. Each side repeats lookups for the same window
  with 200 ms between rounds, so the faster side collects more samples.
  Also run `azami --json member show` against the unchanged everyday Worker.

## Results

### Trial without added load

A 12-second trial of the procedure ran at a one-minute load average of 11 to
19. It preceded this plan and is descriptive.

| Type | Priority | Accepted | Refused | Cause |
| --- | --- | --- | --- | --- |
| Standard | 20 | 16 | 21 | All 21 had a withheld conversation |
| Interactive | 31 | 52 | 0 | None |

### Comparison under load

The one-minute load average rose from 11 to 90 with one caller and from 74 to
119 with nine. Both sides of a row ran at the same time. Milliseconds cover
every answer, including refusals. A withheld conversation is refused at once,
which makes the throttled median look fast.

| Callers | Type | Accepted | Refused | p50 ms | p95 ms | Max ms |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Standard | 6 | 69 (92%) | 0 | 252 | 1,784 |
| 1 | Interactive | 179 | 0 | 17 | 38 | 131 |
| 9 | Standard | 16 | 479 (97%) | 0 | 237 | 2,663 |
| 9 | Interactive | 1,359 | 0 | 37 | 71 | 240 |

Of the 548 refusals, 546 had a withheld conversation and 2 exhausted the
two-second budget. The order is the same in both throttled runs. The sweep
verifies all 13 windows before the load starts. Under load it verifies none to
three of them before its 225 ms per window and two seconds in total run out.
The remaining windows lose their conversation until a later sweep,
and every command from them is refused meanwhile. The unthrottled sweeps verified all 13 windows each time.

Every accepted answer matched the requested window and conversation. The
unchanged everyday Worker, which launchd throttles, refused 8 of 9 commands
during the same two runs.

The refusals within a side are consecutive lookups against a few sweeps, so
they are not independent samples. No A/A pair was run. The simultaneous
comparison supports the direction and its size on this machine.

The [samples](fixtures/service-process-type/samples.tsv) have SHA-256
`9890b72aade5698fcf5a0159713e81fc2a6d88d63427c570f5d30cc36986c043`.

## Decision

Adopted. Set `ProcessType` to `Interactive`. The Worker answers commands that a
person or agent is waiting for, which is the use that launchd documents for
this type. Keep the sweep's handling of a window that it could not verify. No
refusal remained to justify keeping an unverified conversation.

Linux user services have no matching default. Windows Task Scheduler also
starts tasks below normal priority unless the definition sets one. That effect
is not measured.

## Revisit conditions

The result depends on macOS scheduling and on the machine. Reopen if refusals
with `local_observation` recur while the Worker runs at priority 31. Then
measure the sweep before changing its budget.
