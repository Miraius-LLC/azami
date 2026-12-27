# Following a Claude Code conversation lineage

A background fork can receive native input while its source conversation
is still alive and able to receive input. The fork identifies a candidate
destination. A safe seat transfer also needs evidence that this candidate
is the intended continuation of the seat.

## Isolated observations

Two macOS trials used stock Claude Code 2.1.348, disposable homes and
PTys, and a loopback model stub. The process sandbox blocked outbound
network access except loopback. No Herdr, production Server, Worker or
account credential was used. The fixture did not enter text or keys in a
Claude composer.

1. Start A with a fresh session ID and private messaging socket. Send one
   native control input and wait for its transcript and Stop hook.
2. Launch `claude --bg --fork-session --resume OLD.jsonl` with a fixture
   seed prompt from the command line. Sample the process tree, PID
   registrations and SessionStart hooks, then read both transcripts.
3. Connect to the messaging socket from B's PID registration. Check the
   kernel peer PID and UID. Send distinct framed Task and Message notice
   inputs with B's session ID. Run the installed Azami `hook-receipt`
   from Claude's UserPromptSubmit hook. The scratch listener verifies the
   expected session, Delivery ID and token and syncs the matching record
   before acknowledging it. Send a native control to A after B receives
   both inputs. The extended trial also sent wrong-session controls to
   B's socket and launched separate foreground resume and fork cases.

B had a different UUID and a live child under `bg-pty-host`. In the
extended trial the child had been claimed from `bg-spare`, so the child
and its immediate parent did not expose the resume source or fork flag
in their live argv. A foreground `--fork-session --resume OLD.jsonl`
did expose both and reported a new UUID with hook source `fork`.
Ordinary foreground `--resume` reused A's UUID in a different PID and
reported hook source `resume`, while A was still alive.

Both background runs exposed the new PID registration before the
fixture saw B's SessionStart hook. The extended trial subsequently
observed source `fork`. B's transcript copied A's seed and nine record
UUIDs in each run and referenced an A record as a parent. The registered
messaging socket was under `cc-socks` in this fixture. The trial did not
reproduce an `rv/*.sock` layout. The PTY host and its transport are
separate from the registered messaging endpoint.

| Input | B prompt hooks | A prompt hooks | Correlated Azami hook reports |
| --- | ---: | ---: | ---: |
| Task fixture, addressed to B | 1 per run | 0 | 1 per run |
| Message notice fixture, addressed to B | 1 per run | 0 | 1 per run |
| Wrong session controls sent to B's socket | 0 | 0 | 0 |

B's socket peer matched its registration PID and the fixture UID. A's
later native control succeeded in each run. These trials verified real
Claude input and the installed hook's local Receipt format. They did not
exercise Azami Worker routing to a background target, Server admission,
Ledger Receipt recording or seat transfer.

## What each signal establishes

| Signal | What it establishes | Limit |
| --- | --- | --- |
| Kernel UID, PID, process ancestry and start identity | The live process behind a socket, its user and its relationship to the launcher or host. The socket peer PID and UID come from the OS. | An old PID can be reused. A process under the same user can start a legitimate competing fork. Kernel identity does not establish conversation ancestry or seat entitlement. |
| Claude PID registration | The current session claim and candidate messaging path for that process, when checked against a live socket peer. In the sampled background launches it was visible before the hook. | The same account can modify user-owned records. A registration without a matching live peer cannot prove reachability. The sampled fields did not identify the parent conversation. |
| Process arguments | The foreground fork's actual arguments named the source transcript and requested a fork. | The launcher chooses the arguments. Warm background launch did not retain them in the foreground process tree. |
| Transcript UUID and parent links | The new transcript inherited records from A. Ordinary resume retained A's UUID at a different PID. | Copied history establishes a relationship. User-owned transcripts can be copied or edited. Two forks can share the same history. |
| SessionStart source and socket hook | `fork` and `resume` describe how the observed process opened its conversation. Hook correlation ties an accepted native input to one session. | A hook need not arrive before registration, and the source label does not identify who should own the seat. An input-acceptance hook is not proof that a person selected the conversation or finished the work. |

The enrolled Worker can combine these observations under the existing
same-OS-user trust boundary. Current signals establish a live endpoint
and corroborate lineage. They do not distinguish deliberate same-user
spoofing or identify who is at the keyboard.

## Which conversation should hold the seat

Keep A's placement if A and B can both accept input and the provider
has only lineage evidence. Do not choose by latest transcript timestamp,
socket creation, hook arrival or latest turn. Native delivery itself
can make a conversation look active. A provider can support unattended
migration if it supplies a trustworthy, unique continuation event for
the existing placement, such as a managed handoff that explicitly
retires A as the recipient and identifies live B. A provider that
cannot distinguish a handoff from an additional fork should keep the
existing recovery path. An unambiguous verified replacement after A
is gone is a smaller first case than two live descendants.

At the write boundary, pin Team, Member, old placement Event, verified
new target and session, and the provider observation revision. Recheck
them under the existing writer and fence the old placement before
publishing the new one. Revoke old authority and old reservations at
that boundary. If an old input admission won first or remains uncertain,
retain its attempt and accept late Receipts only for that attempt.
Only eligible proven-unsent Task attempts and unadmitted pending Message
notices may move. Keep the original Message deadline, capacity slot and
retry state. Treat a return to an old UUID as a new observation, with no
ability to revive a retired placement. Apply the fence to both sessions
even if A remains interactive.

## Reuse and gaps

- **Rebind writer.** The [shared placement writer](../../packages/storage/src/ledger/rebind.rs#L136)
  already pins placement and destination, guards commit against changed
  observation, and supports outcome reconciliation. Its
  [live check](../../apps/server/src/workers/registry.rs#L836) requires
  the old target to be gone or changed. Reuse the writer and fence. A
  verified handoff between two live targets needs a distinct evidence
  rule before this check can permit it.
- **Claude observations and WorkerHost.** Reuse generation and revision
  checks and the separation between continuity-only and input-eligible
  observations. [WorkerHost](../../packages/plugin/src/worker.rs#L78)
  already exposes native identity and socket resolution. Extract or
  share the existing [registration](../../plugins/herdr/src/worker.rs#L355)
  and [peer checks](../../plugins/herdr/src/worker.rs#L593) with a
  background target provider. A target can be a verified background
  launch rather than a pane. The current Herdr adapter's foreground
  process lookup cannot discover that target by itself.
- **Coordinator recovery.** Reuse its
  [fenced notice handoff](../../openspec/changes/archive/2026-12-27-recover-coordinator-seat/design.md)
  and the existing [input admission](../../packages/storage/src/ledger.rs#L1621)
  and [Receipt rules](../adr/0004-delivery-and-state.md#native-hook-receipts).
  Keep Operator authorization separate from any provider-driven
  authority. Exercise the Worker and Ledger together before claiming
  reliable delivery or unattended transfer.

The next proof to seek is provider evidence for a unique handoff when
A and B are simultaneously routable. The local native transport and
Receipt test does not supply that choice.
