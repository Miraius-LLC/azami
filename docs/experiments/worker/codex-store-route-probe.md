+++
[[trials]]
date = "2026-12-17"
topic = "worker"
trial_kind = "latency"
title = "Verify Codex thread lookup on the queue endpoint"
status = "Adopted"
reason = "Only the live queue endpoint found the fresh thread. Its warm reads completed within the probe budget without starting another Codex process."
anchor = "preregistration"

[[trials]]
date = "2026-12-17"
topic = "worker"
trial_kind = "latency"
title = "Attempt a raw stdio proxy probe against the Codex control socket"
status = "Stopped"
reason = "No response arrived before the harness deadline because the control socket expects WebSocket framing."
anchor = "stopped-attempt"
revisit_when = "Repeat only if a Codex release exposes a documented newline-framed Unix control endpoint."
+++

# Codex thread lookup on the queue endpoint

<a id="preregistration"></a>

## Preregistration

Check a thread loaded before its first turn in an existing local App Server.
Compare a new stdio App Server using the same home (A) with a proxy to the
existing socket (B). As a separate negative control, proxy to a second
running server with a different empty home. Do not submit prompts or use
real credentials. The release CLI is Codex 0.178.0. Compare the exact
`app-server --listen stdio://` and `app-server proxy --sock SOCKET` entry
points. Initialize each connection and request metadata-only `thread/read`
for the same UUID. Time process start through the initialize response and
through the read response. Record raw outcomes without UUIDs or paths.

Use loopback Unix sockets, one serial probe at a time, two warmups, five
A/A and ten alternating A/B pairs, plus five negative probes. Adopt the
probe if the first-turn thread is found on the queue endpoint, the other
home reports absence, and all warm B probes return within 150 ms.
Report any errors and stop the trial if either endpoint loses continuity.
This measures local process and RPC cost without model or Ledger work.

<a id="stopped-attempt"></a>

The first harness attempt timed out before collecting a sample. The
control socket uses WebSocket framing. For B and the negative control,
connect directly over Unix WebSocket, with no child process. Retain the
original A/A and alternating schedule and the 150 ms criterion.

## Conditions

Baseline revision `0a982abb`. The candidate is the correction containing this
record. Entry point `apps/worker/src/delivery/native_input/codex.rs:59`.
The harness used the same Codex 0.178.0 release executable throughout. Its
SHA-256 was `0c74a23811249746933bfb63fa345d14486cd88f199701b600ea503466e27532`.
The host was arm64 macOS 27.3 with 18 logical CPUs and no VM for the trial.
A workspace check shared the host. Load averages sampled after the run
were 17.12, 25.07 and 26.28. Start-of-run load was not recorded. Bun 1.4.5
drove the same initialize and thread-read RPC sequences in both arms. B
timings are the Bun Unix WebSocket fixture rather than an Azami benchmark.

## Results

The Unix server had one loaded thread with no first turn. The new stdio
server returned absence even when configured with that same home. The
server holding the live thread returned it every time. The second server,
with a different home, returned absence in all five negative probes.

| Arm | Samples | Initialize median (ms) | Initialize plus read median (ms) | Initialize plus read range (ms) |
| --- | ---: | ---: | ---: | ---: |
| New stdio App Server | 10 | 23.895 | 24.437 | 19.679–34.561 |
| Existing Unix endpoint | 10 | 0.304 | 0.587 | 0.511–0.923 |
| Different home, existing Unix endpoint | 5 | 0.335 | 0.710 | 0.481–1.144 |

The five stdio A/A absolute read differences had median 0.543 ms and
maximum 6.562 ms. The first raw-proxy attempt produced zero samples and
hit the harness's 30-second timeout. The completed run recorded 39 rows
including warmups. The original [sample journal](codex-store-route-probe-samples.jsonl)
has SHA-256 `ffe956744e2c87b8fade55ae92f2b4aaa4f778893d129485093d4274756f79d1`.
The harness stopped its two isolated App Servers. No turn or input was
submitted. Timing is machine-dependent.

## Decision

Use the existing local endpoint when the Worker can also pin the queue
command to it. A reply from an unrelated App Server cannot justify
refusing input. The direct read starts zero Codex processes. It leaves the
existing queue command and admission path in place when the endpoint is
unknown or its reply is inconclusive.

## Revisit conditions

Repeat the same paired RPCs if the Codex CLI changes its local endpoint
selection or the probe RTT approaches its 150 ms budget on supported
machines. Verify any new endpoint-discovery interface with a wrapper that
routes the queue command to a separate App Server.
