+++
date = "2026-12-21"
topic = "worker"
trial_kind = "latency"
title = "Transfer Worker Receipt intake through a same-PID exec"
status = "On hold"
reason = "Both Unix systems preserved all queued hooks during a 300 ms pause. Candidate exit lost all six pending Receipts on each system."
revisit_when = "A real Worker preserves validated intake and direct delivery reconciliation through both successful replacement and a candidate crash."
+++

# Receipt intake through a same-PID exec

## Preregistration

Follow the earlier failed stop/start trial at
`e62f231e5acb6c68a2e709e75a70c534672fbae7`. Compile a small Unix
receiver with no unsafe code or external crates. Run the shipped
`azami hook-receipt` binary against a private runtime directory. The
receiver uses the production framing and saved acknowledgment with
synthetic envelopes and syncs writes to an isolated spool. Production
session validation, Server reconnection and delivery reconciliation are
outside this transport fixture. A successful result justifies evaluating
those components separately.

Hold the listening socket and the ownership lock through a same-PID
`exec`, with a process-local descriptor transfer through stdin and
stdout. Run six hook invocations at each replacement, comparable to the
six during-replacement hooks across the two managed runs in the prior
trial. Repeat fast replacements and inject a 300 ms delay, a 1.5 s
delay, and a failure after exec. Use six steady hooks before each exec
and another six after the receiver is accepting where applicable. Count
durable files and hook exits without warnings independently. Verify PID,
socket inode and the exclusion of a second lock owner. Keep synthetic
load small and identical across matching samples. Check on Linux and
macOS. Record elapsed time around exec and acceptance, sampled peak and
steady RSS and, where available for this fixture, PSS or physical
footprint. Sampled memory need not capture very short peaks. Published
Worker memory numbers are context, since this fixture excludes Worker
application state.

## Conditions

The driver used the installed hook binaries with clean build identity
`4ed5798dbcb2b8e759f4bc19ec905204f3b7f3c7`. No installed Worker was
called. The driver gave each process a temporary HOME and a private
socket tree, and the hook had only synthetic envelope data. Two
separately compiled fixture images have distinct internal entry checks.
The local receiver performs a file and directory sync before sending
`saved\n`. Both platforms ran through their shared check queues. The
[receiver](in-place-worker-exec.rs) and
[driver](../../../xtask/src/experiments/native/handoff.rs) are isolated
fixtures. From the checkout root, set `scratch` to a disposable build
directory and `hook` to the Azami binary for the recorded revision.

```sh
rustc --edition 2024 docs/experiments/worker/in-place-worker-exec.rs -o "$scratch/old"
rustc --edition 2024 --cfg candidate_image \
  docs/experiments/worker/in-place-worker-exec.rs -o "$scratch/new"
cargo xtask experiment in-place-worker-exec "$hook" "$scratch/old" "$scratch/new"
```

The fixture duplicates the real listener with `AsFd::try_clone_to_owned`
and uses `CommandExt::exec` and `Stdio::from(OwnedFd)` to place it on
stdin. It passes the open file description holding the receipt flock
through stdout. The candidate makes owned copies of both, and the
driver checks that a second open of the lock file cannot acquire the
lock. The fixture does not restore standard streams. Its normal
diagnostics use stderr and its timings use an independent file. A
production implementation must preserve standard-stream behavior rather
than publish a filesystem descriptor on stdout indefinitely.

## Results

[Linux output](in-place-worker-exec-linux.txt), SHA-256
`139b90b515338696449b8a0b7be8732d8b928a9bb80c5932f39060471a02a77a`.
[macOS output](in-place-worker-exec-macos.txt), SHA-256
`3a3dd446aa97169df65a1473dea2d016a4557f803fab274806d85738cbb86215`.
Linux x86-64 and macOS 27.3 arm64 both exited 0 from their final
scheduled payloads for the shared cases. The first Linux attempt
selected an artifact that had already been reclaimed and was rerun
with the installed hook. The first macOS run hit `EINVAL` when setting
a socket read timeout after the hook had closed. The late-case probe
was corrected to read the retained bytes directly. This established
that the earlier observed difference was in the fixture, and both
systems saved all six buffered bodies in the 1.5 s case.

| Case | Linux | macOS |
| --- | --- | --- |
| Fast, two runs | 0.73–0.94 ms to accept; 12/12 saved and acknowledged | 2.37–2.42 ms to accept; 12/12 saved and acknowledged |
| Receive delayed 300 ms, two runs | 300.79–300.82 ms to accept; 12/12 saved and acknowledged | 305.09–307.95 ms to accept; 12/12 saved and acknowledged |
| Receive delayed 1.5 s | 0/6 acknowledged, 6/6 saved after the deadline | 0/6 acknowledged, 6/6 saved after the deadline |
| New image exits without recovery | 0/6 acknowledged, 0/6 saved; exit 42 | 0/6 acknowledged, 0/6 saved; exit 42 |
| New image detects failure and execs the old image | Additional run canceled while queued; no sample | 162.51 ms to accept with an injected 150 ms pause; 6/6 saved and acknowledged |

The two 300 ms runs per platform started every hook before acceptance
opened. Their hook wall times were 299.76–301.29 ms on Linux and
307.75–335.71 ms on macOS. In the fast cases, hooks started after
acceptance reopened, so the forced pause is the stronger evidence for
the OS backlog. The 1.5 s runs prove that buffered bytes can outlast
the hook deadline in this fixture. They do not justify accepting late
receipts in production without the existing provider evidence. A hook
which exits on expiry is no longer available for some peer checks.

| Receiver only | Linux | macOS |
| --- | --- | --- |
| Steady before exec | PSS 477–497 KiB, RSS 2,544–2,580 KiB | footprint 1,328 KiB, RSS 1,840 KiB |
| Steady after exec | PSS 469–485 KiB, RSS 2,536–2,556 KiB | footprint 1,344–1,360 KiB, RSS 1,856–1,872 KiB |
| Maximum sampled after handoff started | PSS 485 KiB, RSS 2,556 KiB | RSS 1,872 KiB; maximum footprint peak reported by the end snapshots 1,360 KiB |

Sampling was about 10 ms plus collection cost and excludes hook
process memory. Linux's sampled transition maximum is lower than the
separate initial maximum. Short transients and old/new kernel mapping
overlap can escape sampling. The numbers bound only the measured probe
samples, not the production Worker's peak or savings. The earlier
managed-vs-standalone trial measured about 17 MiB PSS lower under its
own Linux fixture, with a failed stop/start Receipt gate.

## Failure and recovery

| Failure boundary | Owner and implication |
| --- | --- |
| Candidate check or file selection fails before exec | Keep the current Worker, listener and input generation. Verify the exact pinned image and return path before closing old delivery admission. |
| OS rejects exec without replacing the process | The old Worker still exists. Resume its admission and restore ordinary streams if exec setup changed them. Do not perform path cleanup on the failed handoff. The probe did not exercise this case. |
| New image can execute recovery code | It can exec a retained old image with the same descriptors. The cooperative test performs that recovery after a forced delay; a product would need an explicit one-shot fallback and a durable selection of which image has reached Ready. Old observations cannot become a new proof of the current window. |
| Loader failure, process crash, or hang before recovery | The new image cannot invoke fallback in these cases. With no other descriptor owner, a process exit closes the listener and pending client connections. A hang can exhaust the hook deadline even while the listener is open. The tested image exits 42 after entering the new binary, and queued hooks receive no durable ACK. |
| OS supervision | The current unit has `Restart=no`; the current macOS job has `KeepAlive=false`. Configuring restart can relaunch a configured executable after failure, but it cannot identify the last Ready image or restore the exited process's listener file description. A separately configured socket can keep the listening endpoint alive. It cannot validate a Receipt, sync it, or ACK inside the hook budget. For equivalent failure behavior, still provide a receiver during crash recovery or prove recovery and valid ACK within the remaining per-hook budget. |

[Current Linux unit](../../../apps/azami/src/worker_service/systemd.rs#L185),
[current macOS job](../../../apps/azami/src/worker_service.rs#L454),
[systemd restart](https://www.freedesktop.org/software/systemd/man/devel/systemd.service.html),
[systemd socket activation](https://www.freedesktop.org/software/systemd/man/latest/systemd.socket.html),
[launchd startup and sockets](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html).

For the actual Worker, seal old delivery admission and reconcile any
already-started provider write before crossing the exec boundary. The
new Worker must negotiate a fresh generation and obtain a new window
observation before admitting input. Keep validating and saving Receipts
until the handoff. Drain connections already accepted by the old Worker,
or transfer their sockets and partial input too. Inheriting the
listening socket preserves the accept queue, but does not preserve
already accepted sockets, parser progress, old reconnect state or
ephemeral delivery watches. Separately re-open the durable Receipt
spool after its old lock closes. The listener lock still excludes a
second receiver. Resume intake promptly without waiting for unrelated
readiness, while retaining the same session and peer checks. Prove
late intake and generation reconciliation before adopting this path.
[Listener and cleanup](../../../apps/worker/src/delivery.rs#L7800),
[spool lock](../../../apps/worker/src/delivery.rs#L7522),
legacy transition order at `apps/azami/src/managed_worker.rs:1139` in the baseline revision.

## What a missing Receipt changes

The native outcome and the turn-start hook are separate. When the
durable outcome already says handed off, a missing hook does not undo
the input or make the body vanish. The sender may never see the
started status if no later matching evidence arrives. The Server can
resolve a saved short reference when the Worker reconnects, and replaying
the exact Receipt does not input the body. [Direct delivery contract](../../../openspec/changes/archive/2026-12-27-deliver-directly/specs/direct-delivery/spec.md#scenario-handoff-and-turn-start-are-separate-evidence),
[Server receipt resolution](../../../apps/server/src/workers.rs#L1841),
[Receipt replay](../../../packages/client/src/lib.rs#L1403).

If the native reply is lost, the hook also acts as evidence for a live
attempt. It updates the matching attempt and wakes the waiter, which
can report handoff without submitting again. Without that evidence, an
unconfirmed delivery can stay unknown longer or be retried. Codex is
checked by client message ID or reference against its queue and history,
with two idle observations before another submission. If the outcome
is still unknown, a fresh connection can check again. Other native
paths do not necessarily have Codex's lookup. In particular, a
potentially partial Claude socket write can produce an unconfirmed
retry by the direct Worker. Losing the matching hook in that interval
removes a protection against repeating a body which may already have
arrived. A precise duplicate rate was not measured, and missing a
Receipt is not itself an instruction to resend. [Direct attempt](../../../apps/worker/src/connection/direct.rs#L124),
[retry behavior](../../../apps/worker/src/connection/direct.rs#L624),
[Codex reconciliation](../../../apps/worker/src/delivery.rs#L998),
[Claude socket write](../../../apps/worker/src/delivery.rs#L1147),
[client-side start matching](../../../packages/client/src/lib.rs#L1053).

## Decision

On hold for product adoption. The Unix descriptor transfer is viable
for a responsive image. A hard failure terminates the only live
receiver, and keeping the same success-path PID does not resolve that
failure. No product lines were changed. Windows uses the existing
foreground Worker and has neither this Unix hook listener nor the
managed parent/child path on this revision. Keep that route. If native
automated Receipt intake later requires a Windows update guarantee,
design it on the Windows named-pipe and process boundaries rather
than porting exec. [Windows Worker entry](../../../apps/azami/src/main.rs#L2714).

An initial size estimate, in production source lines, excludes tests.
Of the current 1,874 lines in the managed module and 425 in the host
Receipt module, roughly 1,250–1,550 and 240–330, respectively, could
go if the child protocol, supervision and interprocess Receipt claims
go away. Keep or relocate shared socket helpers, candidate verification,
activation/failure state, generation checks and intake behavior. A
Unix fd handoff plus cooperative recovery would add roughly 250–450
lines. Maintaining an external owner that survives candidate crash,
selects and observes an old image, and preserves validated intake would
add roughly 450–800 more depending on how much existing intake remains.
A launcher that only holds the listener is less code and does not
satisfy the Receipt guarantee. The combined estimate could still be
smaller, but the live receiver and rollback ownership must be decided
first. The figures are a source inventory and a design estimate,
not a measured patch or a reason to claim net savings in production.

## Revisit conditions

Qualify the real Worker from local intake readiness through fresh
Server and window observation. Test queued and already-accepted
connections, successful and failed exec, abrupt candidate exit, and
fallback across both Unix systems. Require no missing or duplicate
Receipts and no duplicate input when a native reply is lost. Measure
Worker PSS and macOS physical footprint, including the transition and
any additional live fallback process. If the candidate needs more than
the hook deadline to restore validated durable intake, retain the
managed receiver.
