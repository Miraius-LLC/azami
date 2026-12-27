+++
[[trials]]
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Project waiting Message counts into Formation Prepare"
status = "On hold"
reason = "The two-Message write p95 exceeded the baseline range on a busy host; this does not establish a repeatable latency regression."
revisit_when = "Compare 200 adjacent before/after pairs per command against before/before differences after the release checks finish."
anchor = "results"
+++

# Waiting inbox hint

## Preregistration

The same Formation Prepare call and Worker credential SQL statement should
carry the hint. Compare release builds from the same base with only the
waiting-inbox change applied. Measure human-mode `message write coordinator`,
`task list`, and `member show` from a verified seat with zero or two Messages
held at the provider. Use separate, identically seeded SQLite Worlds and
the ordinary-terminal substitute pair. Run one CLI at a time under the
shared check slot. Keep the terminal bridge and Server/Worker profile fixed.

Use five warm rounds, then 20 rounds per arm, with one invocation of each
command per round. Use A/A to establish ordinary run variation and reverse
the A/B order between comparisons. Measure wall time until the terminal
bridge returns success and retain each exit code. Stop and preserve the
first failed condition. Compare median and nearest-rank p95 with the local
A/A variation. Treat a repeated increase outside that variation as a reason
to pause; one noisy sample does not establish a regression.

Check the SQL plan for indexed seat and waiting-delivery retrieval. The
matched JSON command keeps the existing SQL and output paths.

## Conditions

Measure the human Member commands through `Member::invoke_text` in
`tests/e2e/src/scenarios/message/read.rs`. The baseline product source
was `689e01dc91dc994b559a6d2502ad28121341d610` with the test-only
`462f85133` head. The candidate product was
`ab6e5e472add4eef373ad85675c63f260931011c`. Both were arm64 macOS
release builds with Rust 1.100.1. The disposable SQLite deployment and
ordinary-terminal Claude coordinator and Codex Member used the same
isolated E2E runner. The release binaries' SHA-256 values were:

- Before: `0f028987aa796e1697cf3cfcfd6a27a773565449ea807ee155e575d3b5582d2d`
- After: `22151265641465ddc24a19d7532d724f4aa7a99aabf681145d322de61b19dbd8`

The one-minute host load at the start of the arms was 7.11, 7.03,
6.56, 6.63, and 6.40, respectively. The shared slot serialized the arms.
Other host activity was present. The fixture sends the same literal
Message body, reads the same verified Member's Task list and status,
and measures first with an empty inbox, then with two held Messages.

Apply the [timing fixture](waiting-inbox-timing.patch) to the E2E
runner on the change and build `azami-e2e --bins`. Run
`azami-e2e <binary> message/read` with `AZAMI_E2E_LEDGER=sqlite`,
`AZAMI_E2E_AGENTS=substitute`, and `AZAMI_E2E_TEAM=claude-code,codex`.
Set `AZAMI_INBOX_TIMING_ARM` for each of A1, A2, B1, B2, A3. Use the
before binary for the A arms and the after binary for the B arms.

## Results

Each arm returned exit 0. All 600 timed CLI invocations succeeded.
The [sample journal](waiting-inbox-samples.tsv) records arm, held
Message count, command, iteration, elapsed microseconds, and exit
code. SHA-256:
`d03e8a407413a658774d6633a4bc833f661a1f7dbbce3ff232120986516558fa`.
The full runner logs include private fixture addresses and are retained
with the journal checksum by the maintainers.

Values are median / p95 in ms. `write` is `message write coordinator`,
`tasks` is `task list`, and `member` is `member show`.

| Waiting | Command | A1 (20) | A2 (20) | B1 (20) | B2 (20) | A3 (20) | A pooled (60) | B pooled (40) |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | member | 16.332 / 22.119 | 16.025 / 17.705 | 16.353 / 19.740 | 17.408 / 21.451 | 16.292 / 24.712 | 16.266 / 22.119 | 16.864 / 20.834 |
| 0 | tasks | 18.520 / 24.242 | 19.289 / 21.193 | 19.364 / 20.683 | 18.308 / 24.132 | 20.242 / 23.062 | 19.041 / 23.062 | 19.229 / 24.132 |
| 0 | write | 18.658 / 22.885 | 18.845 / 24.119 | 18.400 / 21.768 | 19.221 / 26.147 | 18.621 / 22.813 | 18.628 / 23.891 | 18.669 / 25.239 |
| 2 | member | 16.084 / 19.906 | 16.368 / 18.179 | 17.305 / 20.125 | 16.926 / 20.236 | 17.096 / 22.161 | 16.518 / 20.794 | 17.177 / 20.236 |
| 2 | tasks | 17.989 / 20.441 | 18.754 / 21.793 | 19.320 / 24.640 | 20.264 / 23.077 | 20.054 / 25.143 | 18.550 / 24.053 | 19.792 / 24.186 |
| 2 | write | 18.583 / 20.344 | 18.317 / 19.778 | 18.653 / 23.813 | 19.094 / 23.115 | 18.731 / 22.230 | 18.528 / 21.703 | 18.858 / 23.813 |

The candidate uses the existing Prepare exchange. The optional count
projection replaces the original credential SELECT for human-mode
invocations and the JSON mode continues to use the original SELECT.
SQLite's plan on 500 seats and 10,000 delivery rows used the credential,
Node/pane seat, and partial waiting-delivery indexes. Of 20 Messages
for the fixture seat, it counted exactly two. Confirmed, expired,
swept and retired rows, another seat's rows, and a pending Task
did not count. PostgreSQL plan verification is pending.

## Decision

On hold pending a quieter paired measurement. With two held Messages,
the pooled median differences were +0.330 ms for write, +1.242 ms
for tasks, and +0.659 ms for member. Both candidate write p95 values
exceeded the largest before p95 of 22.230 ms. The 20-sample tails
and background load do not establish a repeatable regression or
equivalent performance. Machine dependence is undetermined.

## Revisit conditions

After the release checks finish and the host is quiet, run one follow-up
with only the two-Message condition. Alternate before then after for
200 adjacent pairs of each command, against 200 before/before pairs.
Compare the median of the paired differences with the before/before
difference range. Accept a median difference within that range or
no greater than 1 ms. If it exceeds both limits, attribute the
difference to the CLI, the Prepare RPC or the SQL projection.
