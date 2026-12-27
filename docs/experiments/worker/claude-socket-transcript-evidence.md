+++
date = "2026-12-27"
topic = "worker"
trial_kind = "latency"
title = "Observe Claude socket delivery in the transcript"
status = "Adopted"
reason = "Enqueue appeared in all twenty writes and the applied records depended on turn state. Use matching rows as positive evidence only."
+++

## Preregistration

Compare an idle Claude Code conversation with the same conversation while
the local mock model holds a response. Send the same Worker-format payload
to its private messaging socket once per sample, with a unique delivery
reference. Alternate idle and busy for ten samples each. Establish idle
with the Stop hook and busy with the live model request. Release the busy
request after observing enqueue or after a two-second observation deadline.
Record complete transcript rows, the elapsed time from socket write
completion to observation, and absent rows. Keep failed or incomplete
attempts and do not retransmit.

The trial can identify positive evidence for a matching delivery. The
sample size and entry point cannot demonstrate that a missing row proves
non-submission.

## Conditions

- Baseline `dda5b0b3d5cef4064d9de891fb5358419ccd98b7`,
  `apps/worker/src/delivery.rs`, `claude_delivery_recorded` and
  `claude_payload`. The probe sends the payload directly to isolate
  transcript behavior from Server and Worker state.
- Claude Code 2.1.358, macOS 27.3 on Apple M5 Pro, a private PTY and
  Claude profile, a loopback mock model and no Azami services. One test
  conversation, with shared admission and colocated work.

- Candidate `d568778f8adbda7cf88c71c519001c5fa109fa84` changes the
  reader. It does not change the entry point used to observe Claude.
- The driver writes one newline-terminated JSON object with
  `type=user`, the isolated `session_id`, and `message.role=user`.
  The content is the Worker frame
  `<cross-session-message from-mode="default">…</cross-session-message>`
  with a unique final `[azami-delivery:v3 …]` marker inside the frame.
  An independent file reader timestamps the first complete row seen for
  each reference using the local monotonic clock. The elapsed values
  include reader scheduling. CPU frequency and load during individual
  samples were not measured. Machine dependence is undetermined.

## Results

| Conversation state | Enqueue | Meta user input | Remove | Applied peer attachment | Enqueue min / median / max (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Idle | 10/10 | 10/10 | 0/10 | 0/10 | 13.430 / 19.072 / 25.738 |
| Active mock request | 10/10 | 0/10 | 10/10 | 10/10 | 30.583 / 33.433 / 35.586 |

| Transcript row | Body and qualification |
| --- | --- |
| `queue-operation` / `enqueue` | `content` is the original framed string. It contains the reference in both states. |
| `user` | `isMeta=true`, with a string in `message.content`. The idle notice begins `Another Claude session sent a message:` and wraps the original frame. |
| `queue-operation` / `remove` | `content` contains the same frame and reference. The busy rows have `reason=absorbed_mid_turn`, `commandUuid`, and `deliveryId`. |
| `attachment` / `queued_command` | `attachment.prompt` contains the same frame. The attachment has `commandMode=prompt`, `origin.kind=peer`, and the corresponding queue and delivery IDs. |
| `api-request-blob` | A model-request copy can contain the same reference. It does not establish a separate delivery. |

The busy user wrapper `Another Claude session sent a message while you
were working:` was reported separately. These ten busy samples produced
attachments instead. The regression test also exercises that wrapper,
along with the other supported forms and unrelated or quoted records.

A pilot stopped while establishing its second busy event and retained
two idle writes and one busy write. Those three writes are separate from
the table. The revised driver established all ten busy mock gates and
recorded all ten applied attachments before the per-sample deadline. Its
extra marker-to-Stop correlation timed out for the busy samples. The
table reports receipt and application from the transcript, with no claim
about the end of those ten turns.

### Individual enqueue observations

| Sample | Idle (ms) | Active mock request (ms) |
| --- | ---: | ---: |
| 1 | 21.871 | 33.985 |
| 2 | 13.430 | 30.583 |
| 3 | 24.607 | 31.524 |
| 4 | 16.272 | 33.514 |
| 5 | 24.273 | 30.771 |
| 6 | 15.185 | 30.890 |
| 7 | 25.738 | 35.586 |
| 8 | 14.739 | 33.352 |
| 9 | 25.613 | 33.861 |
| 10 | 14.092 | 34.560 |

### Originals

The original probe and event files are retained in the private verification
record. The listed names identify those files without embedding machine
paths or conversation data.

| Original | SHA-256 |
| --- | --- |
| `fixed/probe.py` | `04dbf0718df9627bcac92bc69def0d20c60cbda2fc2d35d4f67bffacf10ed844` |
| `fixed/samples.jsonl` | `0c41bcd4f06d7dc3bf30a410817a2be8b7500b1cb73cce9bc22cea65bcee2264` |
| `fixed/transcript.jsonl` | `41486631c387d6f18741ceb5e477a9a941e31c9c27b5af50b0b89e09bd71a102` |
| `fixed/summary.tsv` | `5be54f29ba8ce271f995e7dff63708243de06a144ba948879068b3781ff99597` |
| `probe.py` | `d55d6c2495fff237006c4ce9d8a99d2a0c692cc62dc24f9269ffc8db06236398` |
| `samples.jsonl` | `3a1de82d07da09865289e5370c7be9b9646fd340a8d7257c869ac559e66c20ca` |
| `transcript.jsonl` | `7b31cba37f3bd0cb2bb402d6272acfd47ef81f7862f76badcba2ec4d4f2ff306` |

The executed Claude Code binary SHA-256 is
`3d2258f595959d3fc8034b80c91dde095774637dbaddc791b21f5013c35e1763`.

## Decision

Use matching enqueue, removal, or applied input as positive evidence in
the Worker. The E2E count remains a count of applied inputs. The receipt
hook operates on its own prompt-submission event.

## Revisit conditions

A negative conclusion would require the same session and transcript
identity, complete coverage after the write, and a causal boundary
proving that Claude has processed the socket frame and persisted all
corresponding records. A queue-empty observation or Stop alone does not
supply that boundary. Before considering another submission, test such
a boundary against deliberately delayed writes, delayed publication, and
transcript replacement. The twenty positive observations do not
establish this guarantee.
