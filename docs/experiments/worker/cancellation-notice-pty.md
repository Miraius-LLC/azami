+++
date = "2026-12-28"
topic = "worker"
trial_kind = "latency"
title = "Observe Task cancellation in ordinary agent terminals"
status = "On hold"
reason = "All 11 trials observed one cancellation notice and one next Task to the original conversation. Codex reported abandoned while two native dialogs remained unanswered, then recorded a start for the same notice after the response."
revisit_when = "Repeat the same task cancel and one next assignment in a verified native dialog if the notice still reads abandoned after the response, either input is missing or duplicated, or another conversation receives an input."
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

On 2026-12-28, the modal protocol was extended before the next cohort.
Record the unresolved prompt and the input counts first. Submit the first
disposable answer or approve only the read-only fixture print command
in the verified native dialog. Then observe for at most 30 seconds. Treat
the unresolved interval as expected deferral and the preceding no-answer
runs as controls. No interruption is used.

After the no-answer controls showed an abandoned Codex notice at the end
of observation, preregister a timing contrast. Keep each Codex native
dialog open for 32 seconds before responding, and sample the prior Claude
question boundary once at the same interval. Record the notice and next
Task states before responding, then count their actual inputs. This is a
recoverability check at the observed boundary, with no speed claim.

## Conditions

Release build `2a69f579c10719b6ab171dbd91291527d8d2aeea`, source clean.
SHA-256 `497c9d7f3ae9cc4e07f385239fdf3304f1509875055daf20e057b1ba001711a8`.
macOS 27.3 arm64, MacBookPro18,4, 10 logical CPUs, SQLite. Initial load
averages were 5.63 / 6.98 / 6.92. All trials used disposable ordinary
PTYs, isolated configuration, a local Server and Worker, and mock
model responses. Each sampled cancellation used one canceled Task,
one cancellation notice ID, and one distinct new Task.

## Results

| Provider state | Codex 0.180.0 | Claude Code 2.1.358 |
| --- | --- | --- |
| Idle after the original turn completed | 1/1 | 1/1 |
| Active turn, after releasing the held model response | 1/1 | 1/1 |
| Native question, after answering | 1/1 | 1/1 |
| Native approval, after approving the fixture print | 1/1 | 1/1 |
| Native question, after answering at about 32 seconds | 1/1 | 1/1 |
| Native approval, after approving at about 32 seconds | 1/1 | Unmeasured at this interval |

A pass required the original conversation to record the cancellation
notice with the original Task reference once and the next Task once.
The other conversation recorded zero matching inputs in all 11 trials.
The final Ledger observations confirmed a start for both deliveries.
The active-turn samples observed zero applied inputs while the model
response was held. The PTYs still showed ongoing work during that hold.
No automatic interruption or termination of a running tool was established.

In four separate no-response controls observed for about 32 seconds,
the native dialogs remained open and neither input was applied. The
Codex notice was listed as `abandoned`, while Claude listed it as
`received`. In the three additional trials with a response at that
boundary, both inputs arrived once and the same notice ID was recorded
as `turn_started`. The short post-response samples included three in
which the next Task appeared in the applied conversation before the
notice. No ordering guarantee was tested.

The earlier working-turn and compaction evidence was reused for
delivery context, and the earlier Herdr evidence for routing context.
Neither replaced the ordinary-terminal cancellation samples above.
Preparatory attempts that did not reach a verified native prompt
and commit a cancellation were preserved separately.

The evidence set includes CLI and Ledger captures, native transcripts
where captured, and PTY traces. SHA-256 of the original manifest
`samples.sha256` is
`1250f0f9f90676c35b7372c1da31edf747fcf6e988bea6b9b8cd03581770fe4f`.
SHA-256 of `long-samples.sha256` is
`aea3828ccb5ee76473a5797efb2e959a02df2b5feb5c1a1935757265c6782d1d`.

## Decision

Keep the results as a baseline. A conversation with an unanswered
native dialog may defer applying both inputs. The observed Codex
`abandoned` status was reversible after the user response. The
experiment establishes observed delivery in this matrix and leaves
longer dialog holds, approval at the extended interval on Claude,
and interruption of already-running external tools open.

## Revisit conditions

Repeat the same cancellation and next assignment using a verified
native dialog if either input is missing or appears more than once
after the response, another conversation receives it, or the notice
remains abandoned after the response.
