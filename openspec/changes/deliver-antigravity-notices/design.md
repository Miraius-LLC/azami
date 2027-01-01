# Design

An ordinary `agy` process retains ownership of its interaction. The local
shared server is a transport, not the identity of a specific receiving
window.

## Configuration and discovery

Setup offers to write `sharedServer: "auto-start"` only if the key is absent.
Setup offers a silent Antigravity `title` command with the PreInvocation hook
when the `title` key is absent. It preserves `statusLine` and any existing
`title`. The callback receives the current conversation from the foreground
CLI, including idle switches. A command without title output leaves the
terminal title alone. If a custom title is present, setup explains how to
make the setting available. Uninstall removes a value
only when it is still attributable to setup and unchanged. An existing
window can be reopened with `agy` after setup, or the user can open Agent
View with `agy agentview` as an alternative. Verify the actual attachment
either way. Azami never stops or replaces the receiving window or daemon.

Verify the foreground receiver process and its live shared connection
before using its title callback to bind the current conversation to that
terminal. Transcript updates can corroborate a conversation's activity.
When evidence cannot establish the current conversation, keep pending work
recorded and wait. Reuse the
existing window-first seat and first-conversation attachment. Guide a user
whose newly connected window has no conversation to start a turn there.
Publish its verified native terminal as eligible for a window-only seat.
Keep delivery waiting until the foreground callback reports the conversation.
Use the same seat in the Picker when the adapter identifies that foreground
process in its current pane.
A resumed receiver can qualify as soon as it reports its current
conversation and live shared attachment. Exercise the receiving screen
before any local turn in the resumed process. An embedded window remains
visible and ineligible, with reopen guidance.

## Delivery and recovery

Select the transport by runtime capability. Immediately before spawning
the hidden sender, verify same-user process and window identity, both
process generations, live loopback attachment, current conversation and
the offer. Use `--server --resume ID -i NOTICE` without writing keys.
The notice contains the work kind and reference. It carries no work body.

A queue observation does not establish start. Match the notice USER_INPUT
and its first top-level PreInvocation to the original delivery, verified
receiving conversation, and current placement. The local Worker may return
that offer's original delivery rendering once as `injectSteps.userMessage`.
Use a short, fixed `systemMessage` for correlation. Treat the placement
of both entries in the matching conversation as Receipt evidence. The
hook grants no general read authority. A provider transcript may omit
the middle of a long user input even when the model sees it. Task and Report
IDs are supplied by the hook. If the provider response budget prevents
returning the whole body, return the existing read guidance with the
Delivery reference through that hook. Confirm the reference turn only
after the matching conversation history records the correlated guidance.
Save a verified start through the existing durable local Receipt intake.
Its original identity survives a Worker stopping before the Server records it,
even when the provider produces no later invocation.
Uncertain injection retains start-unconfirmed status. Close and reap
the sender after definite acceptance or refusal, or at its deadline when no
hook has taken the body. Whoever withdraws the body closes the sender, so a
turn that already has its body is never cut short. Reconcile possible input without replay.

The provider does not expose an atomic check and submit for the receiving
TUI. A switch detected before submission stops it. A switch in that gap can
leave the notice in the pinned old conversation. Reconcile the observed
conversation once, surface a confirmed mismatch using existing truthful
outcome or notification handling, and do not redirect a possible input.
The original conversation grants no new authority to read the item.

Installed-provider qualification includes a newly started daemon, joining
it, first-window exit, daemon loss, idle switching, drafts, approval, and
sender exit. Tests count started notice turns, successful original-item
reads and inconclusive trials separately.
