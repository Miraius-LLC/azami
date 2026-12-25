+++
date = "2026-12-25"
topic = "herdr"
trial_kind = "latency"
title = "Compare Picker confirmation for one and five windows"
status = "On hold"
reason = "The isolated comparison measures confirmation through the success frame. Results are descriptive pending a quiet-host comparison."
revisit_when = "Repeat the one- and five-window fixture on a quiet host. Collect A/A first and measure the Herdr snapshot count and confirmation wall time before attributing a latency change."
+++

# Picker confirmation for one and five windows

## Preregistration

Measure the time from sending **C** to the Picker to its **Seats added.**
frame, then check the Team roster through the CLI. Compare one selected
window with five selected windows. The proposed change verifies the
selection from a shared Herdr window snapshot and qualifies each selected
conversation. The success condition is a committed seat for each selected
window and an exit status of zero. A failed setup or confirmation does
not contribute a latency sample. The comparison is descriptive. No
adoption cutoff was registered.

## Conditions

- Baseline `ba780910a73618ce9ffa2815ab4d170e13f9513f`, clean macOS release.
  SHA-256 `b8818cd909f21b066170cddc576fbc34dc57f2e56b845744f6192fe6d828f8`.
- Candidate uses the shared selection snapshot in this change, based on
  `d62e3c0274caa103fdaee925f56af1e8b0a687b4`. The measured release has
  temporary diagnostics for the real-agent checks. The diagnostics are off
  in the latency fixture. SHA-256
  `925a6fac8cdc6cf67f41b974b462b38e95750d3109e236b686b060f2b7587f3d`.
- Apple M5 Pro, macOS 27.3, local Herdr 0.9.5, isolated SQLite Server and
  Worker, one run per shared execution slot. A mid-series load reading was
  15.72 / 15.86 / 16.72. CPU frequency and initial load were not recorded.
  Other activity on the development host was not controlled.
- Use an isolated Herdr workspace rooted in a temporary Git repository
  with a substitute Claude coordinator and one or five substitute Claude
  recipients. Wait for the windows to be listed, create the Team from
  the coordinator, then open Picker from the same window. For each ready
  recipient, select the row, press **N**, enter a distinct Role name,
  and press **Enter**. Open the addition review with **Enter**. Start a
  monotonic timer immediately before `pane send-keys C` and stop it
  when `pane wait-output --source visible --match 'Seats added.'` returns.
  Verify that `azami team show` reports the coordinator plus all recipients.
  Repeat with a fresh isolated Team and timing outside setup and cleanup.
- The entry is the Herdr Picker addition review in
  [the Popup controller, line 364](../../../plugins/herdr/src/picker/popup.rs) and
  the executable's reviewed-window check in
  [the seating composition, line 117](../../../apps/azami/src/composition/seating.rs).
  The timer includes the Herdr key-send and observation requests, so it
  measures time to visible confirmation.

## Results

The initial Codex substitute probe could not time the baseline. Its
recipient had no first-input session report and reached **Identity
pending** in both the one- and five-window setups. The candidate-only
probe did reach C, so its measurements do not provide an A/B pair.
The matched comparison used the substitute Claude fixture on both
revisions, with the same visible confirmation and final roster check.
The unmatched candidate Codex probe was 115.092 ms for one window and
113.142 ms for five. These were setup probes, excluded from the paired
values below.

| Windows | Baseline p50 / p95 / p99 | Candidate p50 / p95 / p99 | Baseline range | Candidate range |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 121.735 / 129.999 / 129.999 ms | 120.506 / 125.612 / 125.612 ms | 117.309–129.999 ms | 118.543–125.612 ms |
| 5 | 118.462 / 124.951 / 124.951 ms | 120.282 / 128.342 / 128.342 ms | 116.772–124.951 ms | 113.204–128.342 ms |

All 20 matched runs committed the expected roster and exited zero. Five
pairs were attempted and completed at each window count. Within each
pair the baseline ran first, and the window counts alternated by pair.
Tail values use nearest rank and describe these five samples. The late
A/A check used the same baseline twice per count after the A/B run. It
measured 123.365 and 119.573 ms for one window, and 117.425 and
118.023 ms for five.

[Normalized samples](picker-confirmation-samples.tsv) have SHA-256
`d69fc0e35e3796a7413504e46a3dfeb655894107abb36f62103f2b7efed82989`.
The restricted originals include the diagnostic fixture patch, SHA-256
`edc0410e0c298e2fbb7adad3c255603482d6fd14ef23c3795702466be4adeffe`.
Maintainers can locate the originals using that checksum. Each fixture
stopped its isolated Herdr, Server, and Worker after the run.

## Decision

The confirmation comparison is on hold as latency evidence. The one-window
median decreased by 1.229 ms and the five-window median increased by
1.820 ms. Both changes were small relative to the spread across runs.
Machine dependence is undetermined. The shared read is part of the
correctness change and the comparison provides no evidence that it makes
the visible confirmation faster.

## Revisit conditions

Repeat the same Picker confirmation steps with five or more A/A pairs
first on a quiet host. Keep the same confirmed roster and compare
confirmation latency against the observed A/A spread. Record Herdr
snapshot requests separately to distinguish provider cost from visible
confirmation time.
