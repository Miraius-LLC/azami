+++
date = "2026-12-27"
topic = "herdr"
trial_kind = "latency"
title = "Observe visible idle before the first Codex input"
status = "Adopted"
reason = "The idle control became visibly idle, while none of twelve startup trials reported visible idle before or during a confirmation."
revisit_when = "Repeat the startup observation when the host, agent, or detection rules change. Stop first-input rollout if a confirmation is preceded by visible idle."
+++

# Visible idle before the first Codex input

## Preregistration

Sample the terminal host's official `agent.explain` response from the
start of an isolated stock Codex process through the appearance of a
folder-trust, hook-review, login, or update confirmation. Use three
fresh launches per confirmation and one empty-window control. Preserve
the timestamp of each sample, the first visible confirmation, and every
`visible_idle=true` observation. The stop criterion is one affirmative
sample before or during a confirmation. Send no input in this study.

## Conditions

Use Codex 0.180.0 with `--no-daemon --profile fixture`, Herdr 0.9.5 with
its TUI attached, and the official Codex detection rules 2026.10.11.1.
Copy those rules into the isolated state directory and disable manifest
refresh. Each fixture uses a fresh home and the same loopback model
endpoint. Record visible confirmation text only in the experiment
fixture. The production entry point is
`plugins/herdr/src/observation.rs:1887`.

The measurements ran serially on an 18-core arm64 Mac with macOS 27.3.
Per-sample machine load was not recorded. Platform dependence is
undetermined. Azami commit `d815bd5d8caf3ff84345dc10fa1644555062f4fe`
is the baseline for the accompanying delivery reproduction. The
readiness comparison uses the same Herdr and Codex binaries on both
sides and calls the host directly, without an Azami input offer.

## Results

| Startup condition | Launches | Samples | Screen first observed (ms) | Visible idle before or during confirmation |
| --- | ---: | ---: | ---: | ---: |
| Folder trust | 3 | 283 | 318–325 | 0/3 |
| Hook review | 3 | 309 | 350–367 | 0/3 |
| Login | 3 | 304 | 313–321 | 0/3 |
| Update | 3 | 282 | 287–367 | 0/3 |
| Empty control | 1 | 101 | 284 | First visibly idle at 557 ms |

The typical interval was about 7 ms. The longest gap was 112 ms. An
idle state shorter than a sampling gap could escape observation. The
empty window and a window with a draft were both visibly idle in a
separate control. The hook-review and login displays could report
fallback idle without visible idle. A folder-trust control also showed
that an unguarded prompt can select trust without recording the body.

The route comparison varied the proposed submission path, body size
and window readiness. Starting an independent conversation through an
external App Server never put it on the original window in 15 trials.
The host prompt put the entire body in the intended conversation once
in 10 empty-composer trials and appended it to the draft in 10 draft
trials. In the empty-composer runs it took 0.351–0.405 s from the
prompt request to observing the window's conversation. All 10
requests made before agent detection were refused before input. The
startup hook did not initiate any of the 15 unprompted conversations.

The startup summary SHA-256 is
`cb2c800d68f53d9ad2c61a25d1b7ce9e5e948425f2080210e9b7c03f29e8fcdd`.
The separate route comparison summary SHA-256 is
`6f9c94381ade71d995a9ea1cd712649f35415ab4f95c0b155e50d24d897a54f8`.
The full sample journals and fixture originals contain local paths and
are available from the maintainers using these checksums. The isolated
host and agent processes were stopped after sampling.

Five serial product trials used clean
`63dbd35221b0c7d39ca1a71c4e3376662b1f244a`, SQLite and the official
detection rules. The Worker and both stock Codex panes shared the
fixture's Codex store. Each pane's transcript was restricted to the
conversation ID reported by its own window. The model endpoints
answered locally. Each sample ran the `picker/create` scene in the
Herdr `e2e` example with `AZAMI_E2E_COLD_WINDOW_DELIVERY=1` and
`AZAMI_E2E_COLD_WINDOW_SECOND=1`.

| Input | Exactly one input | Minimum (s) | Median (s) | Maximum (s) |
| --- | ---: | ---: | ---: | ---: |
| First Task | 5/5 | 0.515 | 0.523 | 0.538 |
| First Message after a draft | 5/5 | 0.482 | 0.517 | 0.543 |
| Second Message through the existing queue | 5/5 | 8.309 | 8.336 | 8.509 |

The clock starts before the sender's CLI command and stops when the
fixture can identify the receiving conversation and read the full
body. The first Task and Message also produced a confirmed start
Receipt in each trial. For five samples, the nearest-rank p95 and p99
equal the reported maximum. This series did not measure ordinary A/A
variation or attribute a speedup. In an earlier trial using isolated
per-window Codex stores, the first bodies arrived, but the Worker
could not find the receiving thread to enqueue the second Message.
The five shared-store trials had no `thread_missing` result.
The combined log SHA-256 is
`ea1ea4dd0487771651cbcdcd3261221dda1c97bd320712caa92f90c0418a6e3a`.

## Decision

Use one affirmative visible-idle result just before asking for the first
input. A separate host readiness reply and prompt operation leave a
short interval in which a new confirmation can appear.

## Revisit conditions

Repeat the same startup sampling after a host, agent, or detection-rule
update. An affirmative reading before a confirmation meets the stop
criterion.
