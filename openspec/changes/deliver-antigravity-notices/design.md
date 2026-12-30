# Design

An ordinary `agy` process retains ownership of its interaction. The local
shared server is a transport, not the identity of a specific receiving
window. The same route is available when `azami agent create agy` launches
the foreground process.

## Configuration and discovery

Setup offers to write `sharedServer: "auto-start"` only if the key is absent.
It independently offers the minimal status callback when no status line is
configured. Preserve each pre-existing value. Uninstall removes a value
only when it is still attributable to setup and unchanged. An existing
window can be reopened with `agy` after setup, or the user can open Agent
View with `agy agentview` as an alternative. Verify the actual attachment
either way. Azami never stops or replaces the receiving window or daemon.

Take current conversation evidence from a status callback verified against
the foreground receiver process. Keep custom status lines. SessionStart
and PreInvocation can contribute evidence when their origin identifies the
specific receiver. A shared daemon serving multiple windows or a transcript
update alone cannot identify that window. When evidence cannot establish
the current conversation, keep pending work recorded and wait. Reuse the
existing window-first seat and first-conversation attachment. Guide a user
whose newly connected window has no conversation to start a turn there.
A resumed receiver can qualify as soon as it reports its current
conversation and live shared attachment. Exercise the receiving screen
before any local turn in the resumed process. An embedded window remains
visible and ineligible, with reopen guidance.

## Delivery and recovery

Select the transport by runtime capability. Immediately before spawning
the hidden sender, verify same-user process and window identity, both
process generations, live loopback attachment, current conversation and
the offer. Use `--server --resume ID -i NOTICE` without writing keys. The
reference and fixed read instruction are the only notice content in argv.
Use `azami message read ID`, `azami task list --json` and
`azami task read ID` for Message, Task and Report respectively.

A queue observation does not establish start. Match the notice USER_INPUT
and top-level PreInvocation to the original delivery and recipient
invocation. This establishes notice turn start. It cannot establish a
successful read of the body. Preserve the existing start-unconfirmed
outcome and notification. Close and reap the sender after definite
acceptance or refusal, or at its deadline when the result remains unknown.
Reconcile possible input against the original delivery without replay.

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
