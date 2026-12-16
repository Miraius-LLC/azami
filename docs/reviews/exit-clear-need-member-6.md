# Need review: Exit and fresh restart in managed Claude Code panes

**Decision.** A pane-local parent is needed for coordinator-initiated
exit and fresh restart in the same pane without typing into the agent.
Start with opt-in Claude Code panes created by the Herdr plugin. Enable
signaling a live child only when the runtime can protect an active turn
and an unsent draft. The research establishes launch and identity building
blocks. It leaves that stop condition open.

## Smaller paths and their limits

- **Use the pane directly.** A person can save or discard their draft and
  exit the old agent themselves. The parent can observe actual exit, then
  launch a fresh conversation at the coordinator's explicit request. This
  delivers a useful first slice while safe remote stop is unavailable.
- **Use Herdr alone.** The plugin can launch a manifest command directly
  in a new ordinary split or tab. Reuse that entry point to run the parent.
  The tested `agent start` submits a shell command through the PTY, and
  closing a pane destroys its identity. Releasing Herdr's agent reporter
  leaves the process alive. Foreground process information alone cannot
  reserve a child for safe termination.
  [Herdr CLI and managed panes](https://herdr.dev/tui/docs/cli-reference/#plugins)
- **Use Claude's existing controls.** The launch flag `--session-id` and a
  trusted, synchronous startup hook can identify a new interactive session
  before the first prompt. That hook observes startup. It cannot attest
  that a later draft is empty or stop the live TUI. The SDK controls its own
  stream, with a different human interaction path. Earlier native text
  routes treated slash commands as prompts. The parked Codex design
  observed that a queue request to the old thread still succeeded after
  manual clear. Keep Codex and Compact for later.
  [Claude Code CLI](https://code.claude.com/docs/en/cli-reference) ·
  [SessionStart](https://code.claude.com/docs/en/hooks#sessionstart)

## First version

Use one explicit fresh-restart intent, such as
`azami member restart MEMBER --fresh`, scoped to the acting coordinator's
selected Team and a managed Claude Code Member. If stopping without
replacement is also exposed, `member stop MEMBER` can use the same stop
step and leave the pane open. The fresh flag is the explicit request for
an empty conversation and a seat move. The parent waits for the old child
to exit before creating the new one. The Worker verifies the new child
and the matching startup report before the server can commit the new
placement. Keep resume, automatic handover of active Tasks, Codex and
Compact outside this version.

| What can break | Minimum behavior |
| --- | --- |
| A live turn, approval prompt, draft, or input starts just before the signal | Require actual idle and empty-composer evidence and a stop operation that excludes new human or native input through termination. Pause new Azami delivery admissions while stopping. A status badge, a completed hook, a PTY screenshot, or a confirmation click leaves gaps. With the evidence available today, keep the live child running and ask the person to exit in the pane. |
| Parent or child dies during the operation | Signal only a child still owned by that parent. The result of sending a signal is separate from observing exit. Parent loss invalidates its control endpoint. If the child may survive, leave it for inspection. Keep delivery paused for an interrupted replacement, show the last verified step, and reconcile the original operation before another stop or launch. |
| The old seat comes back through a delayed hook, a manual clear or resume, or a process replacement | Bind the expected startup UUID and report to the child and launch lifetime. Compare the old placement revision in the existing seating write, recheck coordinator and Worker authority, and require a new verified placement. A returning UUID in the same pane cannot reactivate the retired placement. Keep manual clear and resume available to the human and require explicit reseating when they replace the conversation. |
| Work or a Receipt is in flight | Start only after the target's open Tasks and unresolved input are settled. Keep existing one-time admission and Receipt evidence. An exit or startup report does not prove whether earlier input landed. Leave any uncertain delivery tied to its original target and preserve its outcome. A first real Task must reach the new seat once and record its own Receipt. |

Keep the stock interactive TUI, terminal focus, approvals and input. A
fresh restart starts a new conversation and preserves the pane, working
directory, files, and saved transcript. It does not erase terminal
scrollback. The parent can own local launch and cleanup without a second
daemon, a new command queue, or a terminal replica. Test that a manual
exit and relaunch restore terminal behavior, and that quitting a managed
pane affects only its child. [Current seat continuity](seat-continuity-after-clear.md) ·
[Delivery and receipt contract](../adr/0004-delivery-and-state.md#native-hook-receipts)

## Evidence and open checks

Read the source at `cab8bced`, the exit and clear probe at `3356ea34`,
the Herdr and other orchestrator surveys at `82214849` and `686eff56`,
the fresh-seat and command-entry research at `a19985b8` and `cd9575f2`,
and the parked Codex design at `644c7b11`. The earlier controlled trials
showed child exit, same-pane restart, and a distinct startup UUID, but
did not verify the full plugin-to-Azami reseating and first Receipt path.
Test that path in a disposable pane, along with a busy or draft case, a
late report, and parent loss. No runtime checks or measurements were
performed for this review.
