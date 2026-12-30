+++
date = "2026-12-30"
topic = "worker"
trial_kind = "latency"
title = "Bound parallel Codex window verification"
status = "Adopted"
reason = "Verification of 34 unresponsive candidates fell from 5.178 s to 0.762 s, and 50 fell from 7.616 s to 1.066 s. All candidates were still checked."
+++

# Codex window verification budget

## Preregistration

Probe 10, 34, and 50 Codex candidates in the production Worker
verification loop with a responsive and an unresponsive endpoint.
Check that each candidate is probed and that the fixture publishes no
identity. Keep the foreground observation budget of five seconds. Adopt
bounded parallel verification if the serial loop misses the budget and
the parallel loop fits within it without changing the results.

## Conditions

Target `verify_routes` in `apps/worker/src/claude/plain.rs`. The
product baseline is `a2d9ea0ebdb85d02a82e0c52c16303d46bf06137`.
The baseline test revision was `b176f5b2bc201c6f3ec016dc8540ee9e7bdd684e`; the candidate test
revision was `8af7c3f2be7a32a4a7ab10acfb1d3247d9bc9a96`.

The runs used an arm64 macOS development host, one unoptimized test
process per revision, local Unix sockets, and no database. Normal host
activity was allowed. Each size and response mode was sampled once per
revision. The responsive peer returns an empty loaded-conversation list.
The unresponsive peer accepts connection and initialization but leaves
the request unanswered. All candidates use the same synthetic process
identity and no test opens an interactive terminal or registers a real
assistant session. This measures candidate verification, without process
discovery, a real live thread, or snapshot publication.

## Results

| Candidates | Responsive serial | Responsive bounded | Unresponsive serial | Unresponsive bounded |
| --- | ---: | ---: | ---: | ---: |
| 10 | 4.250 ms | 3.949 ms | 1.523 s | 0.306 s |
| 34 | 9.600 ms | 12.709 ms | 5.178 s | 0.762 s |
| 50 | 19.183 ms | 8.042 ms | 7.616 s | 1.066 s |

The serial regression failed at 34 and 50 unresponsive candidates and
passed with bounded parallel verification. Each sample probed all its
candidates and published no identity. The responsive measurements vary
by configuration and are single observations. No A/A spread or tail
estimate is available.

[Raw probe samples](codex-window-verification.tsv), SHA-256 `760766af76dd05998c7725aab1b237f35d1abaa9dd42022c71f86b86cfeadb6f`.

## Decision

Adopt up to eight simultaneous Codex checks. Each check keeps the
existing identity verification and 150 ms socket deadline. The Worker
still derives duplicate sessions from the final results before
publication. Claude verification remains serial. The timeout-bound
improvement follows from overlapping waits. The measured absolute
times depend on host scheduling and the endpoint.

## Revisit conditions

Repeat with live loaded threads and discovery included if observation
latency approaches the five-second budget with bounded verification.
