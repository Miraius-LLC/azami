+++
[[trials]]
date = "2026-12-21"
topic = "worker"
trial_kind = "memory"
title = "Check the dedicated Codex launcher and live Message route"
status = "Adopted"
reason = "The opt-in four-process launch cleaned up after either owner died, and isolated Server and Worker Messages reached real Codex."
[[trials]]
date = "2026-12-24"
topic = "worker"
trial_kind = "memory"
title = "Release the idle dedicated Codex launcher runtime"
status = "Adopted"
reason = "The median paired owner footprint fell by 6.05 MiB while guardian footprint stayed within 32 KiB."
anchor = "idle-launcher-runtime"
+++

# Check the dedicated Codex launcher and live Message route

## Preregistration

Use a disposable Codex profile and loopback model with the existing
dedicated route as the baseline (`b9adad0d`). Compare explicit Unix
listener behavior on stdin EOF with a launcher that can clean up after
either owner dies. Check normal exit, interruption before the listener
binds, and loss of the launcher or guardian with a live TUI. Take
three per-process physical-footprint and RSS readings while idle.
Verify the idle, working and post-input App Server crash cases through
the real Server and Worker. Count original user items in Codex history.
Timing is descriptive, with no matched production A/A.

## Conditions

The candidate adds `azami agent run codex` in
[`managed_codex.rs`](../../../apps/azami/src/managed_codex.rs) and resolves
the protected Codex alias in
[`native_input/codex.rs`](../../../apps/worker/src/delivery/native_input/codex.rs).
An arm64 Apple M5 Pro host ran macOS 27.3 and Codex 0.179.0 with Herdr 0.9.5
for routing. The launcher tests used a plain PTY. Test processes used
disposable profiles. The real Server and Worker used a loopback SQLite
fixture, and Codex used a loopback mock Responses service. No real model
calls ran. One-minute load was about 21 on the shared host. CPU placement
and other users' workloads were uncontrolled. Machine dependence is
undetermined.

## Results

| Case | Time from seated send | History evidence |
| --- | ---: | --- |
| First idle after seating | 4,775.708 ms to first visible item | One input |
| Following idle Message | 335.424 ms to first visible item | One input |
| Working, with a 500 ms controlled tool hold | 704.191 ms to first visible item | One input in the original turn |
| App Server stopped before the mock model replied | 218.018 ms to model request containing the input | One interrupted input after resuming the same thread |

A preliminary live run exposed Codex's protected socket alias. The
original Worker accepted regular Unix sockets and rejected the real alias.
After using the existing Codex alias rules and retaining the connected
peer check, the real Worker delivered to the running TUI. Earlier fixture
attempts also used the wrong PTY device path, an incompatible sender role
or a restart command typed before terminal input modes were restored.
Those runs are excluded from the table. The crash control stopped the
server after the input appeared in the model request, while the mock
response was blocked. It does not measure loss before admission. The
final run used the installed hook's real Worker receipt address. All
four recipient rows recorded start and handoff once. The earlier
history-only run took 4,719.489 ms on the first idle Message, 200.290 ms
on the following idle Message, 604.480 ms during a tool, and 638.606 ms
to the blocked model request in the crash case. The first idle delay
was observed twice. The experiment did not isolate its source.

Closing stdin on a standalone Unix App Server left the listener alive.
The opt-in command reduced the earlier prototype's five processes to four
by moving the EOF watcher into the guardian's event loop. In the final
idle readings, the Azami launcher and guardian used 9.329 and 3.266 MiB
of physical footprint respectively, totaling 12.595 MiB in all three
samples. Summed RSS was 27.891 MiB. These are the two Azami processes only.
The App Server and TUI are additional. Normal exit, launcher SIGKILL and
guardian SIGKILL each removed both children, the rendezvous alias and the
protected socket and lock. Both kill cases also passed while the App
Server was held before bind.

[Selected evidence](codex-window-launch.jsonl) retains the numeric samples
and launcher outcomes. Original journal digests are
`3cae40d6f28551d5e61bfb1bfe6d0103204482e18fcfb9b0beb3edac8e5ed3ea`
for the history-only run,
`1e0bfb28839b30d6c5266c37b0625c87ba9c62b230129780bb2404cf577a68c9`
for live delivery with Worker receipts, and
`0c0e3c60e0c65a53807d00226478d694b489590189b13b3af66d7601793563b1`
for lifecycle and memory. The fixture processes were stopped.

### Review follow-up

On the same platform, use the real dedicated TUI and its public
`thread/loaded/list` endpoint to sample three `/new` transitions on
`a783b2e3`. Check the thread Herdr reports from the first sample in which
the replacement thread is loaded. Vary when the first prompt is typed
in the new thread. The previous and replacement threads were both
loaded in every trial.

| First prompt after the replacement appeared | Last sample reporting the previous thread | First sample reporting the replacement |
| ---: | ---: | ---: |
| 7.079 ms | 50.927 ms | 88.891 ms |
| 306.652 ms | 349.530 ms | 386.158 ms |
| 602.056 ms | 646.087 ms | 680.252 ms |

These intervals are sampled bounds for these trials. They do not bound
transitions generally. The public loaded-thread list supplies
[thread IDs](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/app-server-protocol/src/protocol/v2/thread.rs).
The App Server tracks
[subscriber connections](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/app-server/src/thread_state.rs)
internally. The delivery connection has no public field identifying the
other connection's displayed thread. Keep Herdr as the source of the
observed conversation and use the existing checks, with no additional
sampling or delay in delivery. Machine dependence is undetermined.
The switch trial journal SHA-256 is
`9ed44c078c3487d3350ed6b6d617a6cbc35aef85419e360a5f21ea3750122392`.

The review candidate also repeated the isolated Server-to-Worker
delivery fixture. Cold idle, warm idle, busy, and interruption after
input each left exactly one item. The busy input appeared in the
existing turn. Closing the TUI removed its listener. Timings are
descriptive and retained with the original samples. The review run
journal SHA-256 is
`e286cad879255aefdcb39eaf49474581e97163708eff16dfd4292552956775be`.

## Decision

Use the four-process launcher for opt-in use. A single launcher relying
on stdin EOF would leave this Codex listener running, and cleanup on the
next launch would allow it to remain until a user reopened a terminal.
Do not opt current shell launches in automatically. The current routing
support uses Herdr observation. Launch itself also works without Herdr.

## Revisit conditions

Before default rollout, repeat the live fixture on Linux. Include a
matched cold and warm delivery series and measure whether one can reduce
launcher overhead without losing cleanup after the launcher or guardian
dies. Keep the original two interruption controls and count surviving
processes and protected socket files.

<a id="idle-launcher-runtime"></a>

### Idle launcher runtime follow-up

Compare five alternating baseline and candidate pairs on macOS, using
debug builds and separate disposable homes. Baseline is `b80655942`.
The candidate replaces the foreground launcher with the same Azami
executable after it selects the listener directory. Use matched PTYs and
local stub processes for the App Server and TUI. Once the TUI confirms
readiness, sample the foreground owner's and its guardian's physical
footprint and RSS. Report per-pair deltas and the median. Adopt if the
median owner footprint saves at least 1 MiB, the guardian remains
comparable, and the PTY continuation still works.

Run the existing managed Codex PTY fixture with its stub provider.
In each pair, start both binaries with the same command, wait for the
stub TUI readiness signal, read the owner PID from the shell child and
the guardian PID from the terminal foreground, and then send the same
exit key. The first attempt using macOS `script` stopped before launch
because its stdin was a socket. The PTY fixture provided the controlling
terminal for all five pairs. No provider credentials or model calls
were used. Other host load was uncontrolled.

| Pair | Owner footprint before / after (bytes) | Guardian footprint before / after (bytes) | Owner RSS before / after (KiB) |
| ---: | ---: | ---: | ---: |
| 1 | 9,683,328 / 3,408,304 | 3,506,608 / 3,506,608 | 19,104 / 7,936 |
| 2 | 9,699,736 / 3,408,304 | 3,490,224 / 3,522,992 | 19,104 / 7,936 |
| 3 | 9,748,912 / 3,408,304 | 3,506,608 / 3,522,992 | 19,136 / 7,936 |
| 4 | 9,716,144 / 3,375,488 | 3,490,224 / 3,522,992 | 19,104 / 7,936 |
| 5 | 9,781,680 / 3,408,304 | 3,490,200 / 3,473,792 | 19,168 / 7,936 |

The owner saved a median of 6.05 MiB of physical footprint per pair.
Median owner RSS fell from 19,104 KiB to 7,936 KiB. Guardian footprint
changed by at most 32 KiB. All ten launches exited successfully.
The PTY regression also passed for a group stop, a cooperative stop,
and an isolated TUI stop. Adopt the same-PID replacement. The result
covers the Azami owner and guardian with stubs and debug builds. It
does not quantify the footprint of a real Codex conversation.

The baseline and candidate binary SHA-256 values were
`4a3b4c83428eea64f23b9336024ec36198e6d327ab07ea8f5b39a071c8847c60` and
`b848bf2163ebee4ba198752db27825e1bc41b09f75e755fa827573bab1bdea4b`.
The run journal SHA-256 was
`0061d4fa672e3ce8f240b5c2ccd780f8282a9dffda8673a074aacd488971605c`.
Repeat with release builds and a real isolated conversation when
estimating the user's total memory savings.
