+++
[[trials]]
date = "2026-12-20"
topic = "server"
trial_kind = "latency"
title = "Observe slow Ledger writes before and after writer history reuse"
status = "Adopted"
reason = "Writer waits and holds longer than one second fell from 8.76 to 1.05 per minute after startup. They did not disappear."
anchor = "slow-writes"

[[trials]]
date = "2026-12-21"
topic = "server"
trial_kind = "latency"
title = "Baseline six everyday read commands against the central Server"
status = "On hold"
reason = "Medians ranged from 0.89 to 2.65 seconds, while process startup, network and TLS together took about 25 ms. No candidate was compared."
revisit_when = "Repeat the same six commands against a Server that reuses committed history for reads, keep the raw samples, and compare medians with A/A spread."
anchor = "read-commands"
+++

# Everyday Server after writer history reuse

## Preregistration

Neither observation was preregistered. They describe a deployed Server
under real use. Isolated comparisons with fixed inputs are recorded in the
storage area.

The first observation asks whether reusing committed Team history in the
writer reduces slow writes in everyday use. The primary count is the
`ledger_writer_slow` event from `packages/storage/src/writer_diagnostics.rs:35`.
It reports each writer acquisition or hold longer than one second. The
threshold is the same in both revisions.

The second observation asks where an everyday read command spends its time.

## Conditions

- Baseline `47cd453a`. Candidate `1fd1986e`. No migration separates them.
  Both are everyday builds. Writer history reuse has not landed on `develop`.
- The Server runs in a container on a virtual machine with two virtual CPUs
  and 1.9 GiB of memory, with PostgreSQL 19 and an existing Ledger of about
  80,000 Events.
- Three Workers and several active Teams used the Server throughout. The
  workload was not controlled or matched between the periods.
- The read commands ran from a macOS client on the same private network with
  the candidate CLI.

## Results

<a id="slow-writes"></a>

### Slow writes

Times are in UTC on 20 December 2026. Each row counts events, and one command
can produce both an acquisition and a hold.

| Period | Minutes | Acquisitions | Holds | Total | Per minute | Median (ms) | Maximum (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Before, 13:47 to 14:17 | 29.6 | 108 | 151 | 259 | 8.76 | 1,257 | 3,452 |
| Startup, 14:18 to 14:20 | 2.0 | 1 | 12 | 13 | 6.50 | 1,706 | 2,919 |
| After, 14:20 to 15:08 | 48.6 | 19 | 32 | 51 | 1.05 | 1,320 | 3,483 |

A first five-minute sample starting at 14:19 contained no slow event. That
sample was too short to represent the period. Nineteen of the 51 later events
fell between 15:00 and 15:08. The read commands below ran at 15:00, so they may
have contributed. One burst at 14:25 coincided with a Message sent to eight
Teams. Neither cause was verified.

The swap itself took 0.45 seconds from stopping the old Server to readiness.
During the Server swap, 90 reads completed with no refusal and a maximum of
7.2 seconds. During the Worker swaps, 35 reads completed with no refusal.

Container memory read 397 MiB before the swap and 432 to 444 MiB afterward.
Single CPU readings were 191% before, and 37% to 126% afterward. These are
isolated readings, not averages.

<a id="read-commands"></a>

### Read commands

Each command ran eight times with a 0.3-second pause, starting at 15:00 UTC.
Every run exited with status 0.

| Command | Minimum (ms) | Median (ms) | Maximum (ms) |
| --- | --- | --- | --- |
| `azami --version` | 7 | 8 | 14 |
| `azami member show --team` | 699 | 894 | 1,325 |
| `azami message read --team` | 372 | 946 | 2,117 |
| `azami team show --team` | 669 | 1,077 | 1,715 |
| `azami task list --team` | 884 | 1,100 | 1,726 |
| `azami team list` | 2,006 | 2,653 | 3,210 |

Eight ICMP round trips averaged 0.96 ms. In six HTTPS requests, TLS finished
12 to 190 ms after the start, with a median of 13 ms. The remaining time is
attributed to the Server by subtraction. Its stages were not measured.
Four CPU readings taken a few seconds later ranged from 58% to 112%.

## Decision

Keep writer history reuse. The change in slow events is much larger than the
difference between the measured periods, but the workload was uncontrolled,
so the counts do not establish an exact improvement.

The read-command baseline stays on hold until a candidate is compared. Both
results depend on the machine and its workload.

The [event table](everyday-writer-history-reuse.tsv) keeps the time, phase,
storage entry and duration of every counted event. Its SHA-256 is
`9fcb0ab6e1dd1d19a2e6418bd147294c6e8430c2068c09c5ed329e911e3c4205`.
The original Server logs contain deployment identifiers and stay restricted.
Their SHA-256 values are
`3bc059c3008d43ee0faddea06ade044b42a526f52a38e4027410af947ef1320d` (before) and
`e204540617af4eefd67e0774022d2d704dcf769a4ad1c9dbf02574080205b9d4` (after).
The individual read-command samples were not saved. Only the minimum, median
and maximum remain.

## Revisit conditions

Repeat the event count after read-side history reuse is deployed, over at least
30 minutes of everyday use. Repeat the six read commands with the same client,
save every sample, and compare them with this baseline.
