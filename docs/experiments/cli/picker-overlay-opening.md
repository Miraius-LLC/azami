+++
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
title = "Compare time to the first populated Picker overlay"
status = "In progress"
reason = "The paired timing plan is registered before the isolated overlay runs."
revisit_when = "Run the pinned pair sequence on the isolated Herdr fixture and compare the paired median against baseline repeatability."
+++

# Picker overlay opening

## Preregistration

The panel renderer must preserve the time to the first populated Picker
overlay. Compare the former renderer at
`bf4e49f0b5bd462aeb3cc2dc36bbf960bce07764` against the Picker layout
candidate. Only the Picker executable changes. Record the test executable
commits and their SHA-256 values before starting the timed sequence.

- **Target**: `apps/azami/src/herdr_picker/terminal.rs`, `run` and
  `draw`, as entered by the Herdr plugin's overlay.
- **Endpoint**: Start the monotonic timer immediately before requesting the
  Picker overlay through Herdr. Stop when the first completed window list
  containing both fixture pane labels reaches the attached terminal. Include
  the CLI load and Herdr rendering. Report the elapsed milliseconds.
- **Fixture**: One isolated Herdr 0.9.5 session, one local Worker and Server,
  and two observed Codex windows with synthetic thread IDs in the same Git
  repository and workspace. Use an 80-column terminal with English text and
  the same overlay settings on both sides. Keep Server, Worker, terminal
  client, focus, checkout, and observed windows constant across both builds.
- **Environment**: Native Apple Silicon macOS, the same locked Rust toolchain
  and debug Cargo profile, one overlay at a time. Use the shared work slot
  after competing timed work ends. Record OS, toolchain, CPU, initial load,
  and colocated activity before timing.
- **Sampling**: Warm both executables twice before sampling. Run 6 A/A pairs
  first and then 8 A/B pairs, alternating the side order by pair. Close the
  overlay and return to the same window before opening another. Preserve all
  samples in order. Stop after any wrong fixture state or missing frame
  after 5 seconds, and retain the reason.
- **Criterion**: Report whether the candidate's median paired slowdown is at
  most the greater of 10 ms and twice the A/A median absolute pair
  difference. Report the A/A range and the A/B paired differences separately.
  The samples qualify this local fixture and do not establish a platform-wide
  latency bound.

## Conditions

The timed sequence is pending.
