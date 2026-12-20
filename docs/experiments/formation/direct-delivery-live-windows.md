+++
date = "2026-12-20"
topic = "formation"
trial_kind = "latency"
title = "Direct Message delivery to live agent windows"
status = "On hold"
reason = "Both live providers received the full payload in a single-host acceptance run. There is no paired timing baseline."
revisit_when = "Before comparing speed, preregister a threshold and matched A/A and A/B runs using the same providers, payload, and acceptance-to-input boundary."
+++

# Direct Message delivery to live agent windows

The measured direct-adapter candidate is outside develop.

Method: live-window acceptance with dispatch-to-input samples. No paired speed comparison or A/A spread was measured.

## Preregistration

The acceptance run checks whether `azami message write` reaches live Claude
Code and Codex windows, including a 16 KiB payload, a conversation change,
a Worker reconnect, an unsent draft, and a closed recipient window. Each
model is asked to return only the final synthetic passphrase. The closed
window case checks for a notice in the sender's window. Record one sample
per case. No speed threshold or comparative baseline was specified.

## Conditions

- Candidate `f83137a682d0f6e627326998e2994ab7ee4113ef` includes Server
  `42473c5c`, per-window retry `3d0798cf`, and Herdr integration
  `fb90afe5`. No comparison build. Debug binary SHA-256
  `b8558943c4d3c51927d4500414d146c96c4f3a3fdf1b5fa2a29088dbff69391a`.
- Native Apple Silicon macOS 27.3 and Rust 1.100.1. One host, loopback TLS,
  disposable SQLite Ledger, and a dedicated named Herdr session. CPU
  affinity, colocated activity, and load at sample time were not recorded.
- Existing provider logins were used. Claude Code ran in a trusted
  checkout. Codex ran in a disposable directory and its current session
  was reported to the isolated Herdr manually after a warm-up. Claude
  messages used distinct sender and recipient panes. Codex messages
  were self-addressed from the isolated Team's Coordinator pane.
- Entry point: `azami message write` with a synthetic stdin body.
  The Worker submits the body through
  the direct delivery adapter (historical path `apps/worker/src/connection/direct.rs`).
  The timer runs from CLI invocation to first marker seen in the terminal
  output. Claude Code markers came from the model's replies and give an
  upper bound on input arrival. Codex markers came from the input display.
  Transcript timestamps use the same host wall clock as Ledger acceptance.

## Results

| Case | Delivery route | Bytes | First terminal marker (ms) | Ledger acceptance to transcript (ms) |
| --- | --- | ---: | ---: | ---: |
| Claude Code short | Native session socket | 117 | 859 | 29 |
| Codex short | Herdr fallback | 116 | 332 | 601 |
| Claude Code long | Native session socket | 16,384 | 1,380 | 227 |
| Codex long | Herdr fallback | 16,384 | 865 | 857 |
| Claude Code after conversation change in the same pane | Native session socket | 110 | 978 | Not measured |
| Codex after Worker reconnect with a new generation | Herdr fallback | 114 | 327 | 594 |
| Codex with an unsent draft | Herdr fallback | 110 | 435 | 600 |
| Closed Claude Code recipient, notice to sender | Sender notice | 111 | Not measured | 20 |

All seven live-input cases returned the expected passphrase. For both
16 KiB payloads the complete sent body matched one input in the provider
transcript. The three Claude Code inputs contained the native socket's
`<cross-session-message>` envelope. For each of the four Codex Delivery
IDs, the Worker logged `codex_queue_failed` with `thread_missing` and
the transcript contained the delivered input. With the Codex draft
present, Herdr joined its text to the Message and submitted them
together. These four timings describe Herdr fallback. For the closed
recipient, the Message stayed waiting and the Ledger recorded one handed-off notice. The
terminal showed a shortened notice, so the observer did not match the
full reason. The sender's provider transcript contained the full reason
in one user entry.

The two sample files retain the measurement fields without window or
Delivery identifiers. The transcript filter counted three lines containing
the closed-delivery reference. Inspecting user-message content separately
found one notice with the submit failure reason.

| Evidence | SHA-256 |
| --- | --- |
| [Window observer samples](direct-delivery-window-samples.json) | `fa1e4d7d93a5bd50a90d58c0c43acbdbe11f804b67f0a97bb3892e88da211db9` |
| [Transcript filter samples](direct-delivery-transcript-samples.jsonl) | `8177aafc7f8cb9cb0b8b60d841e4ca404f6be4c025a648b313af2243b763fd19` |

### Follow-up acceptance

The same candidate ran in a new dedicated Herdr session with the same
disposable Ledger. This round checked behavior without timing it.

| Case | Observed result |
| --- | --- |
| Codex after `/new` in the same pane | A separate sender's Message appeared once in the new conversation and received the expected reply. The old transcript did not contain the Message. The new ID was reported to Herdr manually. Self-send from the new conversation using the old seat was refused. |
| Claude Code after Worker reconnect | The same Node connected with a new generation. One input and the expected reply appeared in the existing window. |
| Claude Code with an unsent draft | The Message arrived separately. The draft was still visible in the editor after the reply and was absent from the provider's submitted input. |
| Retry after a blocked window | A real question dialog blocked the window. To exercise Herdr fallback, the native socket of that fixture process was temporarily moved and restored afterward. The Ledger showed a submit failure and `waiting`. Dismissing the dialog allowed the original Message to reach the same pane and process once, without resending it or reconnecting the Worker. |
| Five consecutive Messages | The Claude Code transcript contained all five inputs once and in send order. The agent returned the five codes across three replies. |
| Another window during the blocked delivery | The second window received and answered its own Message while the first window remained blocked and its Message remained waiting. |

An unrelated pane in the new named Herdr session was initially assigned
the same pane ID as the closed recipient in the preceding run. The earlier
waiting Message appeared in that pane's Claude Code transcript and
changed to `handed_off` in the Ledger. The rest of the follow-up used
pane IDs that did not overlap the first session. The observed case used
the same registered Node and a different named Herdr session.

### Native route recheck

The same candidate was built with temporary Worker logging at the
native and fallback handoff boundaries. The logging recorded only the
route and Delivery ID and was removed after the run. The Server,
registered Worker, Ledger, and named Herdr session were dedicated to
the test. The isolated Worker used the same Codex profile as the
disposable Codex conversation to resolve its native queue.

A 5,900-byte Message reached the stock Codex window via the native
queue. The Worker logged native handoff, the transcript contained the
complete body once, the agent returned the passphrase, and the unsent
draft remained in the editor. The transcript contained none of the
draft. The session ID was reported manually, as in the first round.

| Case | Confirmed route and result |
| --- | --- |
| Codex after `/new` in the same pane | Native. The Message appeared once in the new transcript and was absent from the old transcript. |
| Claude Code after Worker reconnect | Native. The same Node reconnected with a new generation. The existing window received one input. |
| Claude Code with a draft | Native. The draft remained visible and was absent from submitted inputs. |
| Retry in the same Claude Code pane | Two attempts submitted nothing while the fixture's native socket was temporarily unavailable and a question dialog was open. Restoring that socket and dismissing the dialog led to one native handoff in the same pane and process without a client resend or Worker reconnect. |
| Five consecutive Messages | All five native handoffs produced one input each, in send order. |
| Another window while the first was blocked | Native handoff and reply in the second window while the first Message remained waiting. |
| Codex profile control | Herdr fallback. The same pane and unchanged, manually reported session ID received a Message after restarting the isolated Worker with an empty Codex profile. The native queue returned `thread_missing` first. |

The direct Codex queue uses its Worker process's `CODEX_HOME` to find the
local daemon socket. Without that socket it starts a stdio App Server
in the Worker's environment. In the first round that environment could
not see the live Codex thread. The profile control reproduced that
failure with the same live thread used in the successful native case.
The Worker's profile changed which queue endpoint it selected. Both
trials used the same manually reported session ID.

### Existing deployment comparison

The receiver's existing Codex transcript contains the full 5,945-byte
input from an earlier delivery. Its completed user item carries the
22-character unpadded Base64URL client ID used by `thread/queue/add` in
the installed Worker build, `3758357f`. The verified native fixture
input has the same client ID format. The Herdr control and the prompt
entered into the fixture terminal both have UUID client IDs. This
identifies the earlier input as a native queue delivery. The transcript
does not distinguish a Unix socket from stdio for that historical
delivery. Only existing logs and the receiver's transcript were read.

## Decision

On hold for a speed decision. One sample per case shows what happened
in this acceptance run. No A/A spread, A/B change, machine dependence,
or behavior after a lost handoff acknowledgment was measured.

## Revisit conditions

For a speed comparison, fix the Message payload, live provider and route
and use the same acceptance-to-input observation boundary in each arm.
Preregister the worthwhile latency improvement and require it to exceed
the A/A spread with equal input and notice outcomes.
