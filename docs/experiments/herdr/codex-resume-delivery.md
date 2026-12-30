+++
date = "2026-12-30"
topic = "herdr"
trial_kind = "latency"
title = "Measure pending delivery after returning to a managed Codex conversation"
status = "Adopted"
reason = "Two seconds reduced the measured wait to 5.24–5.34 seconds and all 20 automatic reconnects retained the draft without a closing-thread refusal."
+++

# Pending delivery after returning to a managed Codex conversation

## Preregistration

A dedicated Codex App Server can retain a disconnected conversation for
its default unload delay. While two eligible conversations are loaded,
the Worker cannot identify the only active destination. A shorter grace
period should reduce the pause after returning to the original conversation.

Use the same managed CLI, Server, Worker, Herdr, and real Codex binaries
throughout the comparison. Use an isolated home, SQLite Ledger, loopback
Responses fixture, and synthetic input. Open and seat a managed conversation,
switch to a previously saved conversation, and wait for that conversation
to be the only eligible one. Submit one Message to the original seat and
return to it with `/resume` without resending. On a monotonic clock, record
the first observation of the original conversation on screen, the only
eligible thread, and the first record of the pending input. Check the
input count again after the turn completes. Retain incomplete attempts.

Take two baseline samples on the default setting. Compare the zero- and
one-second grace periods on a live, isolated App Server with a brief
subscriber disconnect, closing and immediately reopening the display, and
reopening the display while the fixture model is holding an active turn.
Check session and turn identity and exactly one input after reconnection.
Prefer the shortest setting outside the observed automatic reconnect intervals that preserves the checks and delivers the
pending Message to the original conversation within ten seconds of its
display. Run two samples against a binary containing the setting.

## Conditions

The baseline and candidate share the product revision `c76c90abd2fa8c6d22b955e730c765f830a75f51`.
Entry point `apps/azami/src/managed_codex.rs`, dedicated Unix App Server
launch. The candidate appends a two-second override to that launch. The baseline and reconnect probes used Codex 0.180.0 and Herdr
0.9.5 on one arm64 macOS 27.3 host. The real providers used local model
responses and disposable runtime state. Machine dependence is undetermined.

## Results

| Control | First observed original display after return (ms) | Sole eligible thread after return (ms) | First input after display (ms) | In the original / elsewhere | Exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default, 1 | 130 | 60,109 | 60,727 | 1 / 0 | 1 |
| Default, 2 | 132 | 60,156 | 60,768 | 1 / 0 | 1 |

Both baseline attempts failed only the ten-second delivery condition. No
resend was issued after returning. Both disposable world directories and
both dedicated App Server directories disappeared. The A/A spread was
41 ms for input after display. The independent reconnect fixture's first
attempt stopped before accepting a connection. Those results are not
valid observations of a short grace period.


| Reconnect control | Zero seconds | One second |
| --- | --- | --- |
| Short subscriber disconnect | Resume returned a closing-thread error | Same session, turn, and one input at 7 ms |
| Close and reopen the TUI | Same session and one input at 482 ms | Same session and one input at 483 ms |
| Close and reopen the TUI during a turn | Same turn completed with one input at 509 ms | Same turn completed with one input at 482 ms |

The reopen tests keep the App Server running while replacing its display
client. They do not exercise an App Server process replacement. All six
disposable fixture directories disappeared.

Sweeping 18 intervals from 0.8 to 1.5 s twice with a one-second grace
produced 19 closing-thread refusals in 36 reconnects. The fixture
issued those 19 initial requests 997–1,037 ms after the unsubscribe
acknowledgment. With a 15 ms interval
and 450 ms budget, all 19 recovered in at most two attempts. All 36
retained the one original input. Each of the 19 recovered sessions also
accepted exactly one new synthetic input after a successful resume.

Evidence filenames and SHA-256 for the retained logs:

| Original | SHA-256 |
| --- | --- |
| red-1.log | f2c3ad6e40324219f4deaf693fd862868411491c95d7fed63b53de93ffdc166e |
| red-2.log | 59ef725797e0cfc8b9dc688a045c4b7cfaad9695294c7390d3d59d973d902c26 |
| reconnect-boundary-1-typed.log | d5af83683c6aab0992cdd85bff3c8b2daf3021775a684bdb06770203e4709567 |

At the default 60-second boundary, the same closing-thread refusal occurred
in 2 of 8 independent App Servers at approximately 59,998 and 60,006 ms.
Both sessions resumed after one retry, with their original input still
present once.

With a two-second grace, the real Codex TUI automatically reconnected for
all 20 transport cuts from 0 to 2,300 ms. None received the closing-thread
refusal. The client tried at 1–6 ms, then approximately 1,003–1,017 ms,
then 3,005–3,025 ms when the disconnection outlasted the first delay.
All 20 drafts remained visible and were submitted once to the original
session. The TUI source uses incremental delays of zero, one, two, four,
and then eight seconds and
[already retries a closing-thread refusal](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/tui/src/app/reconnect.rs#L65-L150).

When a real TUI's manual resume encountered the two-second closing
boundary, it displayed the refusal and stayed interactive. Repeating the
same resume restored the target and allowed a new input. The old and new
inputs each appeared once. These checks observed the draft during the
automatic reconnect cases and the original input during manual resume.

| Candidate | First observed original display after return (ms) | Sole eligible thread after return (ms) | First input after display (ms) | In the original / elsewhere | Exit |
| --- | ---: | ---: | ---: | ---: | ---: |
| Two seconds, 1 | 126 | 2,106 | 5,338 | 1 / 0 | 0 |
| Two seconds, 2 | 239 | 2,254 | 5,242 | 1 / 0 | 0 |

The candidate's sample spread was 96 ms. Both disposable worlds and their
dedicated App Server directories disappeared.

| Additional original | SHA-256 |
| --- | --- |
| reconnect-auto-ui-2.log | dbf8b68cc6403cfd66de077623bddb0d2a818fb03dc0d686699e0cf2aedc3a65 |
| reconnect-boundary-default-independent.log | dc50e1c732b01fa95a676c574d2fc96b828717b0a0655de3710cb7d8e2054bbd |
| reconnect-manual-ui-2-candidate.log | 0f8bd036934de5f8c7f6028236c84a0c34e8cc0322a32b678ef0357ef38ec7db |
| candidate-two-1.log | 3a2ce9ab6ab5f17399865186a61b7d556e3c69246c1cb34c5f795d858b25503b |
| candidate-two-2.log | e913eee49293367e95de45b03f33ca3917f29ecab32b6f44dca7910f1a4bb6d |

## Decision

Use a two-second unload delay for the dedicated Unix App Server. At the
one-second boundary, 19 of 36 isolated reconnect probes received the
transient error. The two-second value falls between the observed
automatic reconnect attempts around one and three seconds. Manual resume
can still encounter the same transient refusal as at the default
boundary and can be requested again.

The Worker's destination check declines to select a conversation while
two eligible threads remain loaded. This happens before its queue or
steer request. The Worker's path does not issue thread/resume, so a retry
there cannot shorten this wait.

## Revisit conditions

Repeat the reconnect grid and paired delivery controls if Codex changes
its automatic reconnect schedule or thread unload behavior.
