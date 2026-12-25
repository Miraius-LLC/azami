+++
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
title = "Display Picker windows before the Team view completes"
status = "Adopted"
reason = "The staged read showed the Team roster without the two-second timeout in the live samples."
+++

# Display Picker windows before the Team view completes

## Preregistration

Compare the release-profile Picker from `dda80b7f` with a progressive
opening candidate. On one machine and the same deployed Server, open the
Picker in a disposable PTY using the plugin's real invocation context
for two existing seats. Collect two baseline samples per seat and two
candidate samples per seat. Start the monotonic timer immediately
before starting the CLI. Capture the first complete window frame,
complete Team frame, timeout, exit status, and individual stage times.
Allow only Escape to reach the Picker. Keep timeout results. A live
baseline may change if a deployment happens between samples, in which
case compare each revision only against the absolute targets and record
the deployment boundary.

The target is an initial window frame within 200 ms and a complete Team
frame within 1,000 ms. Two seconds remains the read deadline. No claims
about tail latencies on other machines follow from these samples.

## Conditions

- Entry point: [Picker terminal loop](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker/terminal.rs)
  and the staged read in [herdr_picker.rs](https://github.com/Miraius-LLC/azami/blob/ba780910a73618ce9ffa2815ab4d170e13f9513f/apps/azami/src/herdr_picker.rs).
- One Apple M5 Pro workstation, macOS 27.3 build 26C62, Rust 1.100.1,
  optimized binaries, a 150 × 39 disposable PTY, and color disabled.
  CPU utilization and background activity were not measured. The live
  clients and Server were running as usual. No cache flush was performed.
- The Server was at `1cb85960` at the start. Each process ran
  `azami --lang en herdr-picker-popup` with the actual plugin launch
  context for the selected seat and exited with Escape. The retained
  data uses anonymous target labels. It contains no Team, Member or
  machine names, window coordinates, configuration, or credentials.
- The opening window frame contains the source window and the footer.
  The complete Team frame exposes the coordinator's Close action, which
  requires an authorized Team status and roster. The final samples
  detect the current Member's roster row directly. These are frame times
  from process launch. The separately timed read stages can overlap.
  An absent measurement means the stage or frame was not reached during
  the sample.

## Results

The baseline at `dda80b7f` showed its first window frame after
2,013–2,040 ms and timed out in all four openings. The Team roster
never appeared. The instrumented baseline spent:

| Stage | Samples | Observed range (ms) |
| --- | ---: | ---: |
| Local snapshot | 4 | 5.5–221.6 |
| Repository grouping | 4 | 6.3–8.0 |
| Worker enrollment inspection | 4 | 13.6–88.8 |
| Vacant panes | 4 | 52.0–279.1 |
| Member seat discovery | 4 | 316.9–829.3 |
| Member credential preparation and exchange | 4 | 564.7–1,063.1 |
| Team status | 3 | 143.5–713.6 |
| Picker revision view | 1 | 242.1 |

The first progressive prototype displayed a roster in all four
openings, but its follow-up Picker revision view still reached the
deadline each time. The second prototype reused the seating revision
already in Team status for the existing add-only action. All four
openings finished without a timeout. The final candidate additionally
defers Operator credentials to the tabs that use them and preserves
window focus across refreshed rows.

| Cohort | Openings | First window (ms) | Complete Team (ms) | Timeouts |
| --- | ---: | ---: | ---: | ---: |
| Instrumented baseline | 4 | 2,013.0–2,040.0 | Not reached | 4 |
| Progressive prototype | 4 | 19.1–259.7 | 720.7–1,592.6 | 4 |
| Revision prototype | 4 | 21.6–268.2 | 506.7–1,288.1 | 0 |
| Startup prototype | 4 | 12.3–246.7 | 489.1–612.9 | 0 |
| Startup repeat | 4 | 10.8–241.1 | 414.7–596.8 | 0 |
| Final candidate | 4 | 11.0–237.2 | 265.5–904.3 | 0 |
| Final candidate, post hoc repeat | 4 | 10.5–11.9 | 322.5–631.4 | 0 |

The oldest prototype displayed the Team before its separate revision
read finished, so a Team frame and a timeout can occur in the same
sample. The final candidate, `7eb61941`, stayed within one second
for the Team in all eight observations and within 200 ms for the first
window in seven. For a post hoc startup control, three fresh copies of
the same final executable returned `--version` in 7.7–8.3 ms on the
first invocation and 5.3–5.7 ms on the second. That control did not
reproduce the 237.2 ms delay and cannot locate it in the Picker path.
It does not establish a machine-independent performance bound.

The [raw samples and SHA-256 checksums](../fixtures/picker-staged-opening/)
retain every measured opening. The baseline executable SHA-256 was
`f0db0b10d95b98180beb6c4c31335508840049527d4be2959499b22a89378c5d`.
The final executable SHA-256 was
`9b301ab14dfd74a21cce5072604c40f2378fe24308219af0b4cbf45c625839f6`.
The uncommitted prototype executables, in table order, had SHA-256
digests
`4e778572e1f1a0aa7a9b8f6c857bd49bfa9e734a8b5a787d73b0004a4d92a4ef`,
`236fa30433d44798d415859263e91a14d2e4452cce1ae8c685d2516da8bf78d0`,
`cf86272f7c31acfed6c000e6f8847c3865e2c8b9f00484c2c5d037602954bcb0`,
and `339544ec4731eb41e16c359a51ab9bd2e6c5f74e7549d55989c2c9c60ffd890c`.
The measurement instrumentation is outside the change.

## Decision

Adopt the staged read. The Server-side placement lookup alone left
Picker waiting for members' separate credentials and subsequent reads
before drawing. Draw the local window list first, then use the same
authorized Team status request as `azami team show` in parallel with
the vacant-pane read. Use the status revision for add-only plans. The
two-second deadline and existing seating and closure checks still apply.
The 200 ms initial-window target was missed once in the final sample.

## Revisit conditions

Repeat with the same entry point and matched foreground load if initial
windows routinely exceed 200 ms or the Team exceeds one second. Time
the local event subscription and initial snapshot separately when
investigating first-window latency. The experiment does not measure
other machines, long-run tails, or backend-specific changes.
