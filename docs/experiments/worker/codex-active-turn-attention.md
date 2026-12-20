+++
[[trials]]
date = "2026-12-20"
topic = "worker"
trial_kind = "latency"
title = "Compare Codex attention during an active turn"
status = "On hold"
reason = "The protocol probe does not establish a safe production handoff."
revisit_when = "Repeat paired queue and steer trials on the same shared daemon and verify the Worker and receipt path with an explicit ordering policy."

[[trials]]
date = "2026-12-20"
topic = "worker"
trial_kind = "latency"
title = "Establish the active-turn observation fixture"
status = "Stopped"
reason = "Early runs stopped on process discovery, a failed trace assertion, or missing TUI observer notifications."
revisit_when = "Repeat the same gated tool and response fixture with confirmed thread history before measuring input visibility."
anchor = "preliminary-attempts"
+++

# Codex attention during an active turn

The active-turn steering exploration was outside develop.

Targets: the native queue and steering paths described below. Paired A/A spread and Worker A/B latency: Not measured. The timings depend on the host and fixture; machine independence is Unverified.

## Preregistration

Use Codex 0.179.0 and an isolated local Responses fixture. Measure from
external submission to the first model request containing the unique
message. Pin tool completion and the following model response with
separate fixture gates. Vary queue insertion and active-turn steering.
Require the original tool to finish and identify each input in history.
Do not interpret acceptance as evidence of model attention or storage.

Sample at most one initial working TUI case and one queue control, then
repeat paired commands only where needed. Probe stale and completed turn
IDs, approval, review, and compaction separately. No production latency
claim follows from scripted waits or an unpaired sample.

## Conditions

Azami baseline `1fd1986e`. No candidate build. Stock Codex CLI and
daemon 0.179.0 on arm64 macOS 27.3, 18 logical CPUs, shared development
host. A load snapshot was 21.45 / 18.38 / 17.86. The mock used Python
HTTP and a subprocess that waited on a release file. The TUI ran in a
fixture PTY with no flags and opened its own shared daemon. Two independent
clients connected to that daemon using WebSocket over the fixture Unix
control socket. Each initialized with `experimentalApi: true`.

The fixture used its own HOME, CODEX_HOME, package copy and work directory.
Network access was confined to loopback. There was no cloud model traffic.
The mock Responses endpoint issued an inert local tool, waited 500 ms
from submission to releasing the tool, and held the tool's continuation
response for another 700 ms before allowing the turn to finish. The marker
in the request reaching that endpoint measures input visibility to the
model, independently of any generated answer. A queue-only control ran
with the same tool and response gates. The two complete runs used the same
order. This is a protocol probe with repeated scripted conditions, with no
A/A or production latency estimate.

<a id="preliminary-attempts"></a>

The first launch attempts stopped at package discovery and the macOS
sandbox's system `ps` restriction. A manually launched shared socket then
worked, although the exploratory harness assigned case labels incorrectly
after a failed tool-boundary assertion. The first default-daemon run
observed model input but timed out waiting for observer notifications on a
TUI-owned thread. The complete runs read that thread's history instead.
Those preliminary attempts are excluded from the duration table.

Binary SHA-256
`dff4bebb18d09865a49a8175b4872cbeebeef752e60cdce0d061fa94ad5ab7bf`.
The generated schema command was
`codex app-server generate-json-schema --experimental --out ./schemas`.

## Results

| Default-daemon run | Steer in same turn | First queued message | Second queued message | Queue-only control |
| --- | ---: | ---: | ---: | ---: |
| 1 | 528.3 ms | 1,254.8 ms | 1,281.2 ms | 1,279.4 ms |
| 2 | 532.0 ms | 1,255.6 ms | 1,273.7 ms | 1,249.8 ms |

All times start at dispatch of the external input batch, whose calls
arrived within a few milliseconds. The controlled wait accounts for most
of the observed difference. These two samples do not estimate tails.

| Question | Evidence from 0.179.0 |
| --- | --- |
| RPC | `TurnSteerParams` requires `threadId`, `expectedTurnId` and `input` and permits `clientUserMessageId`. The reply returns `turnId`. |
| Attention | The running tool completed. Its result and the steer marker reached the next Responses request in the original turn. |
| Shared daemon | A second connection steered a turn started by the flagless TUI. `thread/turns/list` with `limit: 1`, descending order, and `itemsView: "notLoaded"` returned the current in-progress ID. |
| History | `thread/read(includeTurns: true)` returned a separate user item with `clientId` equal to the supplied ID. Calling steer twice with the same ID produced two stored items. Steer plus queue with the same ID also produced two items. |
| Turn boundary | A wrong expected ID and a completed turn returned `-32600` with distinct messages. After the concrete no-active-turn refusal, one queue add produced one item. A steer delivered just before releasing the final response appeared on the original turn. After a separate steer acknowledgement, interrupting before the next model request left no matching input in history. |
| Approval, review, compact | A regular approval-wait turn accepted steer and made no new model call during a 250 ms hold. It used the input after the test declined the inert tool. Review and compaction refused with `data.codexErrorInfo.activeTurnNotSteerable.turnKind` of `review` and `compact`. Queue then delivered each input in a later turn. |
| Ordering | A steer sent after A and B overtook both. A and B then ran in queue order as separate turns. Manual `thread/queue/start` refused while a turn was active or pending. |

[Selected experiment events](codex-active-turn-attention.jsonl) retain
the original local RPC results, timestamps and synthetic history. Full
journals were recorded under SHA-256
`7be17b54b0ce384d1bb8121003012539634abe0eee5ae57a252bb78ada0d7c98`
and `a18b4f3e623908aa05adde857dfe0d88aa08807e48f509e3f7c83b1ac8db7031`.
The exploratory and first default startup journals have SHA-256
`e1d9e84ae18becd738575136281479915be3a42b1104545b651142aa78ba4014`
and `06f0ed653b95c250e7d9bfd1c783e5909d86f96d94336ce2218228efb95a1624`.

The fixture TUI, App Server and localhost model were stopped after the run.
No fixture process or listening control socket was present at the cleanup
check. The isolated working files and original logs were retained as
temporary evidence.

### Checksums for accompanying artifacts

- [codex-active-turn-attention.jsonl](codex-active-turn-attention.jsonl) — SHA-256 `8a66de5b228cc064f35a041ece94d971fc386bb6b3a53f54e29dcb410b2f8664`.
- [codex-active-turn-worker.jsonl](codex-active-turn-worker.jsonl) — SHA-256 `9fd0c2c42c1abb278960fa6ddd78a38b15fe13d689c2bfe01bf81accfd078500`.

## Decision

Keep queue as the default when delivery must avoid both duplication and
loss. The steer acknowledgement confirms admission only. A transport
timeout, lost reply, or missing history item is insufficient to show
non-admission. The same client ID is a correlation value and cannot make
cross-route replay idempotent. The test also observed acknowledged input
absent after interruption. An atomic, durable handoff or authoritative
terminal outcome is required for automatic recovery with both guarantees.
An older in-flight queue item can read after a newer steer, and a queue
read followed by steer cannot establish atomic FIFO.

If product owners accept expedited private Messages with that ordering
and uncertain-delivery contract, keep the change in
`apps/worker/src/delivery.rs:2127` and
`apps/worker/src/delivery/native_input/codex.rs`. After the existing
authenticated endpoint and input checks, read the latest turn with the
small paginated RPC. Queue when idle or when the optional pre-input check
cannot identify an active turn. Otherwise send steer with the verified
thread ID, expected turn ID and a single correlation ID. Fall through to
queue only on an explicit pre-input rejection such as no active turn,
expected-turn mismatch or typed non-steerable turn, with the original
deadline and permit check. After a sent request with an ambiguous result,
return the existing uncertain outcome and do not submit again. Keep
Tasks and other notices on queue. Estimate 50–80 Rust lines plus fixture
tests, with no new Worker layer. A durable recovery contract is a separate
change.

Claude Code documents that an Enter-sent message during tool execution
can be read when those tools finish within the same turn. The Azami path
and the deployed Claude Code version were not exercised here.

## Revisit conditions

Repeat same-daemon queue and steer with the same tool and input on the
supported production client version. Require one durable input per ID
through reply loss, cancellation and restart, or confirm the explicitly
weaker expedited-Message and overtaking contract before enabling it.
Tagged Codex implementation and current product guidance explain the
RPC, while the fixture supplies the version-specific behavior.
[Codex App Server](https://learn.chatgpt.com/docs/app-server#steer-an-active-turn)
[Codex 0.179.0 handler](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/app-server/src/request_processors/turn_processor.rs#L1306-L1469)
[Claude Code interaction](https://code.claude.com/docs/en/how-claude-code-works#interrupt-and-steer)


## Worker follow-up

The direct Worker sender ran against the stock isolated 0.179.0 TUI and
socket. A 19,840-byte Message with the compact Delivery reference reached
the next model request in the original turn after the existing tool
completed. The same history turn contained one matching `clientId` and the
full original body, SHA-256
`30d5dca1957b9bb69ce80763450d46d006a32505a37638397c88fab2243f1b0d`.
The installed Azami prompt hook emitted one receipt for the reference.
A Task used only the queue and ran after the active turn. A relay held the
steer request until the original turn completed to exercise the rejection
boundary. That case, inline review, and compaction each produced one
`turn/steer` and one `thread/queue/add` with one matching history item.

The relay received the actual Worker RPCs. The hook used the existing
Azami CLI binary and an isolated receipt listener. The experiment verified
local receipt emission, not the Server-side idle resend. The Worker and
the stock TUI used the same tool-gated fixture as the protocol probe. The
follow-up used one sample, with a tool-and-launch delay added by the test
harness, and makes no additional latency claim. The fixture processes and
listeners were stopped afterwards.
[Selected Worker and hook events](codex-active-turn-worker.jsonl).
Full follow-up journal SHA-256
`8c3030c2661014efc1813d1e879da24cc45e70e79a4a03d4337ce3dffd014ccc`.
