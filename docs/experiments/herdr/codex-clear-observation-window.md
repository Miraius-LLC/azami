+++
date = "2026-12-16"
topic = "herdr"
trial_kind = "latency"
title = "Measure the Codex clear-to-Herdr session observation window"
status = "On hold"
reason = "The stock hook waited for a turn. A verified explicit report updated Herdr before a turn and exercised the Worker fence. A pre-turn producer is pending."
revisit_when = "Repeat the paired fixture after an upstream pre-turn identity event is available and test an enqueue after a concurrent switch."
+++

# Codex clear-to-Herdr session observation window

The explicit session-report probe was outside develop.

The timings describe the specific provider versions, fixture and host. Machine independence is Unverified.

## Preregistration

The hypothesis is that Codex 0.178.0 creates the new thread during
`/clear`, while Herdr 0.9.5 keeps the old ID until the new thread's first
turn runs the installed session hook. Changing only the reporting source,
a fixture with the new ID independently read from the TUI should make
Herdr expose that ID without a new turn. The mitigation is viable only
if a trustworthy pre-turn source produces that ID in normal use.

Use the disposable two-pane setup from the
[Delivery probe](../../research/codex-clear-delivery.md), with the
`fad8788a` debug Azami, Codex `--no-daemon`, the stock Herdr integration,
local Responses stub, and no real credentials. Time with the harness's
monotonic clock. Bracket each terminal Enter with a local timestamp and
time completed pane-list polls. Confirm each clear created a distinct
thread through the TUI's status view. Keep markers and aggregate timing
only. Do not use a task receipt as evidence of the foreground thread.

After the initial control turn and Receipt, repeat stock clears four
times with a parking interval of at least five seconds before entering a
fixture prompt. Use two matched pairs as a repeatability check. Alternate
stock and explicit-report samples where possible, with four explicit
reports. In explicit-report samples use the verified status ID with
`pane report-agent-session`, score the next observed ID before starting
any turn, then warm the thread for the next clear. Record clear-to-visible,
prompt-to-observed or report-to-observed delays, and the right-censored
idle interval when applicable. Any invalid sample or stopped attempt
stays in the record.

For a separate, unscored boundary check, arrange an explicit Herdr report
between the Worker's route check and last pre-input snapshot if the fixture
can control the timing without altering product code. Expect definitive
non-submission, or distinguish an earlier Server refusal from a Worker
refusal. Compare one pre-clear successful Delivery with the result. Stop
on an ambiguous TUI ID, a missing receipt in the control, or any use of
a non-fixture endpoint. There is no production adoption threshold for
this diagnosis. An upstream event candidate must show pre-turn identity
and no input to a replaced thread in the same topology before acceptance.

## Conditions

The preregistration was committed at `1edf1d7a` before measurement. The
initial index command resolved to another checkout. Both index rows were
generated from this checkout with the results.

- Baseline and explicit-report candidate used the same Azami debug
  binary from `fad8788a` (SHA-256
  `dab76bc7e1ba5a20f4aa54268f7137b0ef8d02f34388e622a3109f912a34e05a`),
  Codex 0.178.0 (SHA-256
  `0c74a23811249746933bfb63fa345d14486cd88f199701b600ea503466e27532`),
  and Herdr 0.9.5 (SHA-256
  `b077adc578c6792dee34731cb5159a9cb64aa1afa32f8ffc4de7c79929a3b6b0`).
- One bare-metal arm64 macOS 27.3 developer host, 18 logical CPUs, Bun
  1.4.5. Load averages moved from 22.63 / 24.11 / 24.44 to
  24.79 / 24.40 / 24.49 during the work. Background load was uncontrolled.
  One fixture ran at a time. Each used one local SQLite Ledger, stock
  embedded Codex TUIs, warmed fixture threads, and a local model stub.
- The timing fixture reused the prior probe's setup and used
  `bun probe.ts <disposable-directory> <azami> <codex> <herdr> <absolute-bun>`.
  The boundary fixture used the same arguments with `guard.ts`.
  The two scripts are available through the maintainers by checksum.
  The hook trust bypass was confined to the configured fixture hooks.
- Timing starts immediately before the Herdr Enter request and stops
  when a pane-list read completes. A 22 ms sleep followed each
  unsuccessful poll, in addition to the command and scheduler time.
  `/status` supplied independent TUI evidence by the recorded time.
  These times bracket observations and do not timestamp the internal
  attach or the instant Herdr changed its record. Hook timestamps were
  sampled by a sibling hook, in the host clock.
- Entry points are the [Worker pre-input check](../../../apps/worker/src/delivery.rs#L1605)
  and the [Herdr live snapshot](../../../plugins/herdr/src/observation.rs#L248).

## Results

All eight scored timing attempts completed. Every scored stock sample
had the old Herdr ID at an idle read 5,016.94–5,019.92 ms after clear
Enter. The TUI already showed the new ID by 742.40–753.07 ms in those
stock samples. This is a right-censored idle wait. The next prompt was
deliberately withheld for about 5.27 s from clear Enter.

| Boundary | n | Min–max (ms) | p50 (ms) | p95 (ms) | p99 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Stock clear Enter to first new Herdr ID, with deliberate idle | 4 | 5350.59–5503.00 | 5360.22 | 5503.00 | 5503.00 |
| Stock first prompt Enter to first new Herdr ID | 4 | 74.57–225.73 | 79.89 | 225.73 | 225.73 |
| Stock first prompt Enter to observed `SessionStart(source=clear)` | 4 | 30.80–197.42 | 37.70 | 197.42 | 197.42 |
| Explicit report invocation to first new Herdr ID | 4 | 13.31–15.91 | 14.93 | 15.91 | 15.91 |
| Clear Enter to first new Herdr ID, explicit report after reading status | 4 | 766.63–781.58 | 775.42 | 781.58 | 781.58 |

p50 is the conventional median. p95 and p99 use nearest rank and are
descriptive maxima at this sample size. In the two stock A/A pairs,
clear-to-observed spread was 146.27 and 13.12 ms. In the matched-order
explicit pairs, report-to-read spread was 1.46 and 0.83 ms. Comparing
clear-to-observed across the cohorts demonstrates removal of the
deliberate wait for a turn. The different trigger conditions prevent
attributing that difference to a faster Herdr implementation. Machine
dependence of the elapsed times is undetermined.

The first eight-attempt pilot completed the visible-ID observations,
but its additional hook logger could not run through the Bun shim in
the disposable HOME. Those rows are preserved as a pilot and excluded
from the scored distributions and hook inference. The scored run used
the absolute Bun executable in that hook. No hook from either the new
thread or the old thread's SessionEnd was observed in the four scored
stock idle intervals.

The one separate boundary run used a Unix-socket relay in the disposable
Worker's Herdr path. The relay let the first snapshot pass and paused
the second request while the fixture reported the known replacement ID
to Herdr. The report plus independent pane-list read took 14.01 ms.
Before resuming the snapshot request, that read already showed the new
ID. The real Ledger recorded the offer, session binding and admission,
then `delivery_input_not_sent`. The Worker logged
`before_input: binding_mismatch` and the task projection exposed
`session_mismatch` under `no_eligible_native_route`, with no queue call,
turn, or Receipt. Recovery remained blocked. The same run's control
had one enqueue, one turn, and one Receipt. The relay provided ordering
for this correctness test, with no inference about natural race
frequency or how long a real producer would take.

Published observations and the projected and Ledger boundary evidence
are in [the sample journal](codex-clear-observation-window-samples.jsonl),
SHA-256
`d18e22b32460daafd4a90b87d12ffc2adfeca3b8d054ac92198c195f1bfb6899`.
Maintainers can provide the fixture scripts by SHA-256
`08b360bddd573ec78689316616b87e9ae200ec554985e033f5aa0bd137de0300`
(timing) and
`196c6af1195625553c445ee11461fe7a62c4d907a79871b25792a70b50d6c002`
(boundary). The omitted setup logs contain disposable machine context
and were excluded from the published rows. All three disposable fixture
servers and Workers exited and the fixture sockets were removed.
Temporary originals were retained.

## Decision

On hold. Publish a verified new attachment at the runtime's switch
using the existing session-report path if that signal becomes available.
The stock hook needs a turn, and the direct report trial needed a
fixture-only source for the ID. The existing Worker re-read stops input
after Herdr has the replacement ID. It cannot protect a switch between
that read and enqueue.

## Revisit conditions

Repeat the paired fixture with the same pane and workload after a
trusted runtime provides a pre-turn attachment notification. Require
the new ID to be visible during the same five-second idle interval and
retain the no-input result across the guarded ordering. Separately
require no input when the attachment changes after the Worker snapshot
and before native enqueue. A fast report alone cannot establish the
second criterion.
