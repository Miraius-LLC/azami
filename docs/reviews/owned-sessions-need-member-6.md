# Need review: Azami-owned agent sessions

**Decision.** Proceed with an opt-in Codex launch that gives Azami a
verified connection to the runtime behind the normal Codex terminal UI.
Deliver a real first Task to a blank seated pane first. Add explicit Compact
on the same connection once its behavior alongside manual use is verified.
Existing panes retain their current launch and Delivery paths.

## What requires a native connection

- The fresh-seat probe (`a19985b8`, `docs/research/codex-fresh-seat.md`)
  found that a stock, blank Codex TUI had an internal thread ID, but Herdr
  had no reported session and the standalone queue needed a rollout. A
  private App Server accepted the first input without a rollout. The probe
  verified turn start and the later hook identity, while Azami still used
  its existing seating rule. Herdr can start an agent and report session
  identity. An early session report helps only if that same thread is
  already addressable for native input. If upstream supplies both before
  the first turn, stock panes can use that path with less launch code.
  [Herdr integration docs](https://github.com/herdrdev/herdr/blob/master/docs/versions/0.9.0/website/src/content/docs/integrations.mdx) ·
  [Codex App Server](https://learn.chatgpt.com/docs/app-server)
- Giving Codex an initial prompt at launch can create the session without
  typing into the pane. It still starts a turn ahead of seating and leaves
  Compact unsolved. Asking users to attach to a private App Server themselves
  is enough for an early trial if the Worker can verify the attachment.
  An opt-in launcher is the smallest way to make that pairing dependable
  for routine use. A shared daemon can give a thread the wrong pane
  environment for Member commands and hooks. The per-pane trial preserved
  it at the cost of one extra process and 43.3–57.5 MiB of additional summed
  RSS in its samples. Full Azami acceptance remained open.
  [Per-pane trial](../experiments/worker/codex-native-queue-pickup.md#per-pane-app-server-results)
- The command probe (`cd9575f2`, `docs/research/agent-command-entry.md`)
  found that sending slash text through the Codex queue or Claude messaging
  socket made an ordinary user turn. Codex has a typed Compact request on
  the App Server that owns the thread. Claude's owned streaming process
  compacted successfully, while a second process resuming the same session
  failed to change the first process's live context. Claude Remote Control
  serves signed-in clients and does not establish a supported Azami control
  path for an ordinary live TUI. Assess Claude SDK launch separately when
  there is a need for Compact on Claude and a usable way to preserve human
  interaction.
  [Codex compaction](https://learn.chatgpt.com/docs/app-server#trigger-thread-compaction) ·
  [Claude SDK streaming input](https://code.claude.com/docs/en/agent-sdk/streaming-vs-single-mode) ·
  [Claude Remote Control](https://code.claude.com/docs/en/remote-control#requirements)

## Smallest useful release

1. Launch one Codex App Server alongside its normal TUI in an opt-in local
   path. Seat a blank pane once the exact live thread is verified and
   addressable. Deliver the actual first Task through the native queue,
   then verify the hook Receipt and a seated Member command. Confirm that
   replacing or switching the thread after seating delivers no input to
   the replacement. A loaded thread list alone proves presence in the
   server's memory. It gives no assurance about which thread the TUI shows.
2. Once that works, offer one explicit Compact action for the closed Task's
   current assignee, such as the proposed `task close --compact`. Require
   a current coordinator, a verified idle runtime and a way to refuse or
   serialize a concurrent manual turn. Keep Task close and Compact outcomes
   separately visible, and require correlated completion evidence for
   Compact. If the runtime cannot safely coexist with manual input, the
   fresh-seat workflow is useful on its own. Leave other slash commands,
   automatic compaction, Claude SDK launch and a custom UI for later.
   [Task authority](../../packages/application/src/authorization.rs#L133)

## Responsibilities and failure boundaries

- **Launch and death.** A local launcher owns its child processes, a private
  same-user socket, the selected working directory and pane environment,
  and cleanup of those resources. Closing the TUI should clean up its own
  server. On disconnect or exit, invalidate the route and keep the seat
  visibly unavailable until fresh evidence establishes the endpoint.
  Start recovery with an explicit relaunch. Reopening a transcript alone
  gives no proof that the original live target survived or accepted input.
  Verify that a Worker restart does not take the interactive TUI with it.
- **Identity and Delivery.** Reuse the verified Node, pane, session and
  placement revision. Tie local endpoint evidence to the launch lifetime
  and withdraw it on thread switch or process replacement. Keep the
  existing one-time input admission. A native enqueue acknowledgment,
  a hook Receipt and a completed Compact are separate evidence. If input
  might have happened before a process or stream died, preserve the
  uncertain outcome and avoid another input, including on Task close retry.
  [Seating check](../../apps/server/src/workers/registry.rs#L770) ·
  [Delivery and Receipts](../adr/0004-delivery-and-state.md#native-hook-receipts)
- **Direct use and portability.** Keep the real Codex TUI in the foreground
  for typing, approvals, and manual slash commands. Azami sends Task text
  and typed Compact through the local runtime connection. The launcher and
  App Server can run in a regular terminal on supported platforms.
  End-to-end seating and Receipts still require a host integration that
  supplies verified session evidence. Use Herdr for the first acceptance
  run and keep its pane reporting at the existing Worker provider boundary.
  Confirm that the launcher and native control work in a plain terminal
  before claiming portability. Additional host adapters can follow demand.
  [Worker provider boundary](../../packages/plugin/src/worker.rs#L50) ·
  [Codex terminal UI connection](https://learn.chatgpt.com/docs/app-server#connect-the-cli-terminal-ui)

Reviewed the cited probes, upstream documentation and the Azami source at
`0c0b3a9f`. Runtime checks and new measurements were outside this review.
