# Need review for managed Claude Code exit and fresh restart

## Recommendation

Define Azami's terminal-independent parent and seating contract first.
Build the opt-in launcher and explicit seating path for Claude Code. It is
needed when a coordinator must stop an agent without entering text, keep the
pane, and start a clean conversation that can be addressed before its first
turn. Defer signaling an interactive pane from another window until the
runtime can jointly guarantee an idle turn, an empty draft, and exclusive
stop admission. In the meantime, let the user exit from Claude itself and
use the same fresh-start path after the parent observes the exit. This
gives a usable first slice without changing how the user types in Claude.

## Terminal boundary

Use an Azami-owned parent as the foundation, with an opt-in local entry
such as `azami agent run claude`. On Unix, launching, signaling, waiting
for a child, and starting a new session do not require a multiplexer API.
Keeping interactive Claude in the same terminal does require a controlling
TTY and correct foreground process-group handling. Prove the same
foreground, resize, Ctrl-C, and exit behavior in Herdr, tmux, and a plain
terminal before claiming support for all three. The recorded launch
fixture only exercised Herdr. [Terminal foreground process groups](https://www.man7.org/linux/man-pages/man3/tcgetpgrp.3.html)

The Herdr plugin can launch that same parent, then observe and display
its pane. Split placement, picker integration, and Herdr's pane metadata
are conveniences specific to that host. The parent and the launch-bound
Claude hook supply the session identity in every terminal. Keep the
Worker credential and explicit coordinator seat change. A tty name,
Herdr pane ID, or provider UUID supplied by an unverified caller cannot
take their place. [Herdr plugins](https://herdr.dev/tui/docs/plugins/)

This separation is viable for local lifecycle control. It is incomplete
for seating and delivery outside Herdr. The bundled Unix Worker currently
constructs a Herdr provider (`apps/azami/src/main.rs:2322–2338`), and
seated CLI resolution reads `HERDR_PANE_ID`
(`apps/azami/src/main.rs:1908–1919`). A non-Herdr seated workflow also
needs the existing Worker to resolve the managed instance, prove the
caller's launch context, and route native delivery and receipts to the
current session. Reuse the Worker and the existing Node/pane/session
binding (`domain/formation/src/run/seating.rs:30–36`). An opaque ID for a
managed terminal can fill the pane field if it is stable for that parent
and never reused across parents. A fresh child changes the session field.
Keep this seam small. The parent owns launch, stop, fresh restart, and
proof of the current launch. Seat authorization belongs to Azami. Herdr
implements an adapter on top of that contract. It may host the first
end-to-end acceptance run. Qualify the parent and proof with Herdr absent
as well, so Herdr metadata cannot become an implicit requirement. A
successful run in Herdr establishes interactive behavior for that host.
Validate tmux and plain terminals before declaring their seated workflow
supported.

Draft admission does not belong to either launcher or plugin. The
tested Herdr API supplies neither an authoritative Claude composer
state nor a stop interlock. A plain TTY likewise has no knowledge of
text Claude has already consumed into its composer. A terminal input
gate alone also misses native delivery and remote human input. Remote
exit needs the provider or a genuinely exclusive owner to guarantee
idle, draft-empty, and no new input together. Until then, use the
observed local exit path in every interactive host.

## Evidence and alternatives

- In the recorded Herdr 0.9.5 and Claude Code 2.1.348 fixture, SIGTERM stopped
  the foreground agent and a fresh launch kept the pane and terminal IDs.
  The startup hook reported the chosen UUID before a first turn. A prior
  transcript remained on disk. The separate plugin-split fixture proved
  direct parent launch in the same pane, but automatic hook registration
  and Azami reseating in that split were untested. See
  `3356ea34:docs/research/agent-exit-clear.md` under “What worked” and “A
  Herdr-only path.”
- The current Herdr manifest opens a picker only
  (`plugins/herdr/popup/herdr-plugin.toml:8–20`). Herdr's `agent start`
  submits a shell command through the terminal, and closing the pane
  discards its identity. A manifest-backed plugin pane can start a parent
  directly. Keep that parent as the sole owner of its child in that pane.
  See `82214849:docs/research/herdr-orchestration-survey.md` under “What the
  Herdr API supplies.” [Herdr plugins](https://herdr.dev/tui/docs/plugins/)
- Sending `/clear` over the Claude messaging socket produced an ordinary
  prompt. Clear worked in an owned print-mode stream, a different
  interaction model from the user's TUI. A local human `/clear` remains
  available for ordinary manual work. See
  `cd9575f2:docs/research/agent-command-entry.md` under “Isolated runtime
  observations” and `686eff56:docs/research/orchestration-survey.md` under
  “Local probes.”
- A private Codex App Server addressed a blank thread in the
  [fresh-seat trial](../research/codex-fresh-seat.md#observed-behavior). The
  paused design separately recorded an accepted enqueue to the old thread
  after the TUI cleared it (`644c7b11:openspec/changes/own-codex-pane-sessions/design.md`,
  “Installed-build ordering probe”). Initial thread
  discovery leaves that race open. Keep Codex and compact out of this slice.

## Smallest scope

Opt in when the parent first launches Claude, whether invoked directly
or by the Herdr plugin. Keep one coordinator
action with an explicit target, for example the proposed
`azami member restart <member> --fresh`. The team can follow the existing
verified coordinator context. In the first slice the parent accepts it
after the previous child has exited. It starts Claude with the chosen
`--session-id`. A launch-bound `SessionStart` command hook must agree on
provider, current launch, and UUID with source `startup` before Azami accepts
work for the replacement. A plain Herdr report or a matching UUID in argv
alone is insufficient. Verify native delivery readiness separately.
Successful launch can leave a pane ready to seat. Only an explicit
coordinator request can move an existing Member's seat. A standalone
`member stop <member>` is worth exposing when guarded coordinator exit
without a relaunch is useful in its own right. Keep recovery in the
existing status and seating workflow. [Claude CLI reference](https://code.claude.com/docs/en/cli-reference)
[Claude hooks](https://code.claude.com/docs/en/hooks#sessionstart)

## What can break

| Boundary | Minimum protection and recovery |
| --- | --- |
| Active turn or draft | The fixture's SIGTERM canceled a live turn, and the tested Herdr APIs exposed no draft flag. A completed hook or idle badge leaves room for a draft or a new turn. Even a human confirmation in another pane leaves that race open. Signal only after the provider or owner can affirm both conditions and prevent human, remote, or native Azami input from starting until the stop takes effect. Until that exists, leave an interactive child running and tell the user to finish or save their work and exit from Claude. No screen or keystroke capture. |
| Parent or child loss | Signal only the still-owned child, keep ownership through exit observation, and launch at most one successor. A PID or a label alone cannot recover ownership. Once the parent is gone, report the affected pane and last verified phase, withhold lifecycle operations and fresh seating, and let the user inspect a possibly surviving child. A failed launch leaves an identifiable stopped or unseated pane with a next action. No automatic respawn after quit or uncertain stop. |
| Seat revision and stale evidence | Recheck the coordinator, verified Worker, old binding, and expected placement event at the seat write. Commit a new revision only for the verified new launch. An old child, resumed transcript, stale hook, or a local `/clear` cannot revive or inherit the old seat. Test direct Claude `/clear` or resume mid-attachment. Gate managed delivery if the current session cannot be verified at admission rather than treating a stale startup hook as ongoing proof. Existing member-entry validation already compares binding and placement event (`packages/storage/src/ledger/member_entry.rs:382–401`). |
| Delivery during the gap | At stop admission, fence new input for the old placement and decline when that Member has open work or unresolved input. Keep old Delivery and Receipt evidence tied to the old binding, including late receipts. Stop, timeout, and a lost reply do not establish non-submission. Never redirect or automatically replay an unresolved Delivery to the fresh session or via Herdr. Ordinary delivery can resume after explicit reseating and verified native readiness. Reconcile an uncertain operation before repeating it. See `domain/formation/src/run.rs:1197–1227` and `:1234–1294`. |

The user's normal Claude pane should retain the working directory, login
environment, permissions, full interactive TUI, and direct keyboard use.
A fresh start replaces conversation context. Scrollback and saved
transcripts remain. Verify focus, resize, Ctrl-C and normal exit in a
disposable pane with the parent in the process tree. Also verify a missing
startup hook, parent loss, stale seat changes, and delayed delivery before
shipping. A read-only pane can avoid human drafts, but it changes this
experience from the start and would need explicit opt-in. A second input
queue, terminal proxy, persistent supervisor service, or a common lifecycle
protocol has no demonstrated need here.

This was a document and code review. No pane, signal, or delivery tests
were run.
