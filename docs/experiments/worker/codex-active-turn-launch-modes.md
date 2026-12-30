+++
date = "2026-12-30"
topic = "worker"
trial_kind = "latency"
title = "Compare active-turn Message delivery across Codex launch modes"
status = "On hold"
reason = "A profiled embedded resume queued for the next turn. The managed App Server delivered in the original turn at the next model step."
revisit_when = "Repeat the paired resume fixture after an embedded server exposes an authenticated active-turn endpoint, and require the same turn and one input across reply loss."
+++

# Active-turn Message delivery across Codex launch modes

## Preregistration

Compare a new managed Codex, a new ordinary CLI launch, and a new
`--no-daemon` launch. Repeat with a seeded conversation on the managed
route and with paired profiled resumes, with and without `--no-daemon`.
Use the same synthetic Message and hold the recipient's first Responses
request for four seconds after the send returns. Release a local tool
call so that the original turn has another model step before completion.
Measure from the start of the sender's CLI fixture invocation to the
first matching user-role input in the recipient's rollout. Compare its
turn ID with the original turn. Check that the model sees the body and
that the body occurs once in the target and zero times elsewhere.

## Conditions

The product revision was `3a9462fad3ce53448a57fc68445d055954bb6d0b`.
The entry point was `message/write` in the Herdr E2E example. The
Worker's input route is in `apps/worker/src/delivery.rs:3481–3494,3872–4040`.
The fixture ran real Codex 0.180.0, Claude Code 2.1.358, and Herdr 0.9.5
on a 10-core arm64 macOS 27.3 development host. Each run had a disposable
home, Herdr instance, Server, Worker, SQLite Ledger, and loopback-only
model responses. Co-located workload and CPU frequency were uncontrolled.
The profiled cohorts used the same fixture profile and seeded an empty
working conversation before seating. The held prompt was submitted after
seating, independently of the launch arguments. Only the fixture control
prompts used the terminal. Message bodies entered through Azami.

## Results

| Launch | From send to rollout (s) | Same-turn inputs | Recipient inputs | Duplicates |
| --- | --- | ---: | ---: | ---: |
| Azami managed launch | 4.503, 4.460 | 2/2 | 2/2 | 0 |
| Ordinary `codex` with the complete isolated package | Not measured | — | — | — |
| Ordinary `codex`, daemon auto-start disabled in the fixture | 4.540, 4.550 | 0/2 | 2/2 | 0 |
| New `codex --no-daemon` | 4.985, 4.509 | 0/2 | 2/2 | 0 |
| Azami managed resume | 4.503, 4.495 | 2/2 | 2/2 | 0 |
| `--no-daemon --profile fixture resume` | 4.517, 4.548 | 0/2 | 2/2 | 0 |
| `--profile fixture resume` | 4.564, 4.491 | 0/2 | 2/2 | 0 |

The complete ordinary package could not auto-start its daemon in the
sandbox. Both attempts stopped at process inspection before the Message.
With daemon auto-start disabled in the disposable home, the same plain
command started an embedded App Server and delivered both Messages on
the next turn. This isolates the command from the auto-start behavior.
The already-running shared daemon was exercised separately. Two attempts
showed the body to the model in the next turn, with an initially
unconfirmed sender-side receipt. They did not reach the duplicate check
and are excluded from the table.

The [trial journal](codex-active-turn-launch-modes.tsv) includes the
individual attempts and hashes. Each measured delivery in the table
had zero copies in other conversations.

The elapsed times include
 the fixture command round trip and the deliberate
four-second hold. They characterize this workload. The boundary at issue
is whether the model sees the Message before completing the original turn.
No successful sample recorded the body while the original response was
still held. The sample sizes cannot establish tail latency or machine
dependence.

The matched and reverse-order profiled runs both routed the Message to a
separate stdio App Server. It reported `thread_not_loaded` and accepted a
queue item. Removing `--no-daemon` leaves the named profile. Codex 0.180.0
also excludes the shared daemon when it sees `--profile`.
[Codex launch selection](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/tui/src/daemon_startup.rs#L65-L89)

Initial direct-launch attempts pointed the Worker at a different
`CODEX_HOME`. They returned `thread_missing` and were excluded from the
matched delivery comparison. The trial journal retains timeouts and
pre-delivery failures. Original hashes are in the normalized journal.
Maintainers can provide access to the restricted E2E logs by hash.

## Decision

Use the existing managed Codex launch or managed resume when a Message
must enter a working conversation before that turn completes. The
dedicated App Server gives the Worker the live, verified endpoint for
`turn/steer`. That RPC accepts input into a known in-flight turn and
requires the matching `expectedTurnId`. The fixture's held request still
had to yield before the model could read the Message.
[Codex App Server steering](https://learn.chatgpt.com/docs/app-server#steer-an-active-turn)

The embedded TUI keeps the live turn inside its own process. Opening a
second App Server against the same profile can reach the queue and saved
history. It has no live turn to steer. Reissuing the request on that
endpoint leaves the queue behavior. This trial makes no product change.

## Revisit conditions

If Codex exposes an authenticated active-turn endpoint for the embedded
TUI, repeat the matched profile-resume pair with the same held tool and
Message. Require the original turn ID, one input in the intended
conversation, zero in other conversations, and no duplicate under a
lost reply or a turn boundary.
