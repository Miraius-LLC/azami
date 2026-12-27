+++
[[trials]]
date = "2026-12-27"
topic = "herdr"
trial_kind = "latency"
title = "Use the lookup budget for one selected window"
status = "Adopted"
reason = "Verified delayed Claude and Codex lookups while preserving rejection of a replaced conversation."
revisit_when = "Repeat the isolated lookup when foreground qualification or its deadline changes."
anchor = "lookup-budget"

[[trials]]
date = "2026-12-27"
topic = "herdr"
trial_kind = "diagnosis"
title = "Return an observation error on the short pane deadline"
status = "Declined"
reason = "All six delayed calls still failed, with exit 8 instead of exit 15."
revisit_when = "Revisit the error classification separately if reads that exhaust the entire lookup deadline need better diagnostics."
anchor = "timeout-error"

[[trials]]
date = "2026-12-27"
topic = "herdr"
trial_kind = "latency"
title = "Selected-window measurement before fixture authentication was corrected"
status = "Unmeasurable"
reason = "The fixture used an obsolete credential for the seating view and made no task-list calls."
revisit_when = "Use the enrolled Worker to prepare the same isolated seats before measuring."
anchor = "fixture-setup"
+++

# Selected window observation budget

## Preregistration

Use the same macOS CLI `task list` with an isolated Worker, SQLite Server,
Claude PTY peer and fake Herdr endpoint. Baseline `712603225`. After the
Server Prepare begins, gate the next foreground read and release it 300 ms
after the endpoint receives the request. Count six delayed and ten undelayed
CLI calls per cohort, and one known conversation replacement. Check the
initiating request, exit status, and whether Execute was sent. Preserve failed
attempts. Compare the undelayed wall-time medians and ranges, with 10 ms as
the practical local margin. No platform-wide latency claim is supported.

## Conditions

The test at `apps/azami/tests/shared_entry_compat/native_seat_acceptance.rs:178`
launches `azami --json task list --team TEAM` from the existing Claude seat.
Run it with
`cargo test --locked -p azami --test shared_entry_compat herdr_task_list_waits_for_a_verified_claude_seat_and_rejects_a_replacement -- --nocapture`.
The separate Codex fixture exercises the selected read inside the Herdr
plugin with a 250 ms foreground delay. It ran as
`cargo test --locked -p azami-plugin-herdr selected_codex_window_reads_past_the_background_pane_budget`.

All runs used macOS 27.3 on physical Apple M5 Pro hardware, Rust 1.100.1,
debug binaries, a warm build cache after the initial build, and serial
CLI invocations. Builds used at most two jobs. Host-wide load during the
paired follow-up was 24.67–25.42 over one minute. Individual undelayed
samples had no injected delay. Other host work was not controlled.

The red fixture is commit `65b94cc84`. The accepted source change is
`8d0951992`, with code in
`apps/worker/src/claude/qualified/observation.rs:383` and
`plugins/herdr/src/observation.rs:385`. The paired follow-up kept the same
compiled harness and swapped the isolated CLI binary. Order was baseline,
candidate, candidate, baseline. Binary SHA-256 values in that follow-up:

- Baseline `038b92d3326e0c2ab1987cd29e8c2098e0f6c32f228ae02b9c63647a5736df67`
- Candidate `19bc38047f8e602c29dc6bd053edd0885bb79cfb58d2b8763975c935b2e85f8b`

## Results

### Lookup budget

| Cohort | Delayed refusals | Replaced conversation | Undelayed median (range) |
| --- | ---: | --- | --- |
| Baseline, initial | 6/6, exit 15 | exit 15, no Execute | 22.22 ms (19.35–47.07), n=10 |
| Lookup budget, initial | 0/6 | exit 15, no Execute | 21.10 ms (19.63–31.50), n=10 |
| Baseline, paired follow-up | 12/12, exit 15 | 2/2 exit 15, no Execute | 21.46 ms (18.83–43.96), n=20 |
| Lookup budget, paired follow-up | 0/12 | 2/2 exit 15, no Execute | 21.70 ms (18.65–34.03), n=20 |

The baseline-only median spread across the two paired batches was 1.17 ms.
The baseline-first pair changed by +2.08 ms and the candidate-first pair
by −1.06 ms. Both are within the 10 ms margin. The aggregate difference
was +0.24 ms. These samples do not establish quiet-host or tail latency.
The selected Codex proof changed from no verified conversation to the
expected conversation on the same fixture (one run on each revision).

### Timeout error

An uncommitted prototype kept the short pane deadline and surfaced its
expiry as a local observation error. The baseline harness refused all six
delayed calls with exit 8. The replaced conversation still returned
exit 15 without Execute. The undelayed median was 22.68 ms (20.57–37.92,
n=10).

### Fixture setup

One earlier run stopped at the seating view with
`RemoteAuthenticationRejected`. It made zero delayed and zero undelayed
calls. The subsequent runs used the enrolled Worker view.

[Per-call measurements](selected-window-read-budget.tsv) SHA-256
`40e82b0c7a07b56efb1c463a833f4a0acf02eefdeb1019b40448beed25b5f55f`.
The full test logs and the declined prototype are available from the
maintainers. Each fixture stopped its isolated Server and Worker. On the
initial setup error the test runtime dropped the fixture processes.

## Decision

Use the existing lookup deadline for one selected window. A distinct
error would explain a failed lookup while still refusing an authorized
caller whose evidence takes 300 ms. The accepted change uses the time
already available, keeps the same identity checks, and leaves the
background pane budget in place. The threshold at which a real process
responds depends on machine conditions. The results reproduce a failure
mechanism and do not identify the cause of failures without stage evidence.

## Revisit conditions

Repeat the gated and undelayed CLI cohorts if the proof source or deadline
changes. Require the delayed valid seat to pass, the conversation
replacement to stay refused, and the undelayed paired medians to stay
within the preregistered margin.
