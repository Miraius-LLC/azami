+++
date = "2026-12-28"
topic = "worker"
trial_kind = "latency"
title = "Observe Task cancellation in ordinary agent terminals"
status = "In progress"
reason = "The shipping build needs a state-by-state check of cancellation input and the next Task in the original conversation."
revisit_when = "Reopen a missing or undetermined state with the same native terminal, a confirmed provider wait, and one original notice and one subsequent Task input."
+++

# Task cancellation in ordinary agent terminals

## Preregistration

| Item | Plan |
| --- | --- |
| Question | Does one committed cancellation reach the intended conversation exactly once, and can a distinct next Task arrive there without answering, approving or interrupting the previous work? |
| Target | `tests/e2e/src/scenarios/task/cancel.rs`, the seated `azami task cancel` entry point, and the native receipt and conversation observations. |
| Revisions | Server, Worker and CLI fixed to release build `2a69f579c10719b6ab171dbd91291527d8d2aeea`; no product comparison. |
| Conditions | Sequential on a shared macOS arm64 development laptop. Private PTYs, fresh HOME and SQLite, verified local TLS, real Codex 0.180.0 and Claude Code 2.1.358, loopback-only mock models and fixture credentials. Record hardware, release digest, and concurrent load with the originals. |
| Prior evidence | Reuse the earlier working-turn and compaction delivery observations for their stated boundaries and the earlier Herdr cancellation body observation for routing context. They do not establish state-specific attention for ordinary terminals. |
| Samples | One trial per provider per uncovered state. Idle needs a completed previous turn; active needs the real provider's in-progress turn and a held mock response; question and approval need an actual visible provider prompt. Generic assistant text is insufficient for a blocked modal. |
| Outcomes | Record old Task and notice IDs, actual inputs, original conversation, old work state before and after, and the subsequent Task input and Receipt. An acceptance or a receipt alone does not establish attention or that tools stopped. |
| Bound | At most 60 seconds after cancellation per state, and approximately 30 minutes for this cohort. No synthetic answer, approval, or interruption to meet the bound. If a provider cannot produce the required prompt, report the state as unobserved. |
| Evidence | Preserve public-safe counts and SHA-256 of the disposable originals. Latency is descriptive only; no timing comparison or speed claim. |

## Conditions

Preregistered. See the per-run conditions and result artifacts before interpreting an outcome.

## Results

Not measured at preregistration.

## Decision

In progress. Adoption or support claims require a matching conversation and the actual state evidence.

## Revisit conditions

Rerun unresolved states only with the same user-visible conditions and a verified prompt. Preserve blocked and timed-out attempts.
