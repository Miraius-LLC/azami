+++
date = "2027-01-02"
topic = "cli"
trial_kind = "latency"
title = "Ask the seated Codex window about another session"
status = "Adopted"
reason = "The median command stayed within 5 ms of the baseline, below the registered 10 ms limit, and only a side conversation needs the question."
revisit_when = "Repeat on an idle machine if Codex stops naming its session in commands, or if its loaded-thread reply grows beyond one page."
+++

# Cost of recognizing a nested Codex

## Preregistration

A command from a Codex inside a managed Codex window must not use the
window's seat. Codex names its root session in `CODEX_SESSION_ID`. The
candidate compares it with the seated conversation and asks the window's App
Server only when they differ. Stop if an ordinary command is refused, or if
the median of the whole command grows by more than 10 ms.

Time `azami --json member show` with the seated session (`own`) and with a
session that the window has open beside it (`side`). Take 20 rounds after one
excluded warm-up in each run, alternating which binary goes first.

## Conditions

- Baseline `dcaef0e51`, candidate `19b72ad58`, both `azami` release builds.
- Entry point: `apps/worker/src/claude/native_codex.rs:266`.
- Apple M1 Max, 64 GB, macOS 27.3, rustc 1.101.0.
- The ordinary-terminal `member/reject-nested-agent` scene with a debug Server
  and Worker, SQLite, and a substitute App Server. Times include the request
  to the process that starts the command.
- Other work shared the machine. The one-minute load was 87 to 99 during the
  A/B runs and about 31 during the A/A run, so the tails are descriptive.

## Results

Milliseconds. The paired column is the median difference within a round.

| Comparison | Form | Pairs | First median / p95 | Second median / p95 | Paired |
| --- | --- | ---: | ---: | ---: | ---: |
| A/A | own | 20 | 31.967 / 73.742 | 29.714 / 54.392 | -1.100 |
| A/A | side | 20 | 30.681 / 52.533 | 35.014 / 95.016 | +3.189 |
| A/B | own | 60 | 47.919 / 99.791 | 46.892 / 115.299 | +1.623 |
| A/B | side | 60 | 49.849 / 92.405 | 53.523 / 106.784 | +4.300 |

The differences are close to the A/A variation. All 320 timed commands
succeeded. An earlier attempt stopped before its first sample because the
fixture wrote to a folder that did not exist.

In a separate window with Codex 0.180.0 and a local model, the candidate kept
the seat for the conversation, a child agent, a command typed with `!`, a side
conversation, and the conversation after a child ended and after compaction.
It refused `codex exec` started inside the window. One connection and question
to that App Server had medians from 0.37 to 1.56 ms, with a maximum of 19.2 ms.

## Decision

Adopted. In an ordinary terminal, a command and a child agent compare two strings. Only a
side conversation or a nested Codex adds the question. The result depends on
the machine, and Linux was not measured.

On 2027-01-02, a later check found that the candidate had compared a Herdr
seat in Herdr's own form, so every Codex command in Herdr asked the question.
The shipped comparison uses the native conversation ID in both places. It also
requires the seated conversation to be open in the same App Server.

The same day, one run of each comparison timed those changes in a Herdr pane,
with baseline `733ae3051` and candidate `8e0aef0dd`. Both were release builds,
with 20 rounds after a warm-up. The one-minute load was 8 to 13.

| Comparison | Form | Pairs | First median / p95 | Second median / p95 | Paired |
| --- | --- | ---: | ---: | ---: | ---: |
| A/A | own | 20 | 27.606 / 31.483 | 27.166 / 35.668 | -0.186 |
| A/A | side | 20 | 27.272 / 35.808 | 27.696 / 47.476 | +0.114 |
| A/B | own | 20 | 31.272 / 38.755 | 32.228 / 41.818 | +1.648 |
| A/B | side | 20 | 30.472 / 39.250 | 33.968 / 43.684 | +3.210 |

Both forms stay below the 10 ms limit. In the samples file, `before` and
`after` name the first and second binary, which are the same build in A/A.

## Revisit conditions

Repeat on an idle machine if Codex stops naming its session in commands, or if
its loaded-thread reply grows beyond one page. Apply the same 10 ms limit.

## Originals

- [Samples](nested-codex-caller-samples.tsv), SHA-256
  `a0af3277e0a95425d9df5c1ac069c1429da5ca3fe7e7479126f07f5fbb96d722`.
- [Timing patch](nested-codex-caller-timing.patch), SHA-256
  `e73e02d7eb4db98ae7d7c2b0e8dd93da38fe8f76d825964f624f4bc85b8016f1`.
- [Herdr timing patch](nested-codex-caller-herdr-timing.patch), SHA-256
  `47e0b1329ee8828a7b922d504e49325b989450b88764f2712a54752c09f2c490`.
