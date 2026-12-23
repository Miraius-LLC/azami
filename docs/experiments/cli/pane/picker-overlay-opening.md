+++
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
title = "Compare time to the first populated Picker overlay"
status = "Adopted"
reason = "The final renderer stayed within the registered warmed overlay-opening tolerance in the local Herdr fixture."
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

The host was an 18-core Apple M5 Pro running macOS 27.3, Herdr 0.9.5
and Rust 1.100.1. The attached terminal was 80×24 with the default Herdr
sidebar, which leaves about 52 columns inside its overlay. Both sides used
their locked Cargo dev profile and the same synthetic windows, SQLite Server,
Worker, formation and native Herdr client. No inference ran. No product
deployment participated. The baseline build and final candidate both reported
clean source.

The harness opened the manifest's existing overlay with
`herdr plugin pane open --plugin azami --entrypoint picker` and supplied
the executable directory in `PATH` and `AZAMI_LANG=en` for each request.
The final run also supplied the same loopback origin and disposable Operator
configuration to both executables. The terminal observer waited until the
overlay showed both fixture window names and the closure key. It used the
same monotonic clock for the two builds. The shared queue wait was zero
seconds in both timing runs. Other work remained on the host. The one-minute
load before the draft and final runs was 19.34 and 25.82, respectively.

| Build | Revision | Binary SHA-256 |
| --- | --- | --- |
| Baseline | `bf4e49f0b5bd462aeb3cc2dc36bbf960bce07764` | `d3c823d35fd30ebf91cc15b927ca33024abc04f986b68ee7d741ddff4b61f4ff` |
| Draft | `ec8d5fba63b95b44f41baabccaeffa1df3a0bcd3` | `8e6fb2b1dd471db29e0d830deb972b543b8afa73851fed53dc7373efc04734c1` |
| Final | `a3a975482348ebf6010f55110eef7b4ee083dff3` | `97bff70c39473afb1f45dd928e9c4083481606f59cd309970bf31efe5e730009` |

## Results

Each completed run has two warmups per build, six A/A pairs and eight A/B
pairs. Times are milliseconds. The pair change is candidate minus baseline.

| Run | A/A range | A/A median absolute pair change | A/B baseline median | A/B candidate median | Median paired change | Full paired range | Allowed paired increase |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Draft | 45.574–582.350 | 62.361 | 350.690 | 403.648 | −51.988 | −111.306 to +313.927 | +124.721 |
| Final | 152.811–669.617 | 111.105 | 359.884 | 201.075 | −111.441 | −323.518 to +211.181 | +222.210 |

The draft timing completed. Its subsequent Teams capture stopped when the
disposable Operator process lacked an explicit origin. The corrected visual
run supplied the origin and completed. The visual comparisons also used an
independent pass with the sidebar collapsed to give the Picker 80 and 160
columns behind real Herdr overlay borders. These visual checks did not
contribute timing samples.

- [Draft samples](picker-overlay-opening-draft-samples.tsv) SHA-256
  `144ef89df0d7f4a2be36366d72d8587fba3e496ecfb2e34d3c25b70ddc0a5ceb`.
- [Final samples](picker-overlay-opening-samples.tsv) SHA-256
  `55fc2061c121d00d9b3f2f5ac544c10843476d676e71ae2c8b423b93790600b4`.

The harness stopped its isolated client, Herdr Server, Azami Server and
Worker before removing the temporary fixture. The private visual captures
and original run conditions are retained by the maintainers. Use the record
and sample checksums when requesting them.

## Decision

The final candidate met the registered local regression tolerance. The
A/A variation and the positive end of the paired range prevent a speedup
claim. The outcome applies to this host, debug profile, fixture and load.
Other machines and release profiles are unmeasured.

## Revisit conditions

Repeat the same installed Herdr overlay entry point with the paired opening
metric and registered gate if future Picker changes add work before the
first populated list or a user reports a repeatable delay. A lower-load
cohort is needed to resolve effects smaller than the measured variation.
