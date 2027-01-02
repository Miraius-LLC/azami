# 0019 — Build on a proven foundation

**Status** Accepted (2026-12-24).

## Context

Azami decided which window an agent runs in, and whether a Message had
arrived, in several places. Each symptom was fixed where it appeared, so
fixes kept breaking neighboring cases. The tests that used real agents were
ignored by default, and some checks accepted a Ledger record as proof of
delivery. Product code also branched on agent names, so adding an agent
meant editing the whole workspace.

## Decision

This section describes the foundation that Azami commits to reach.
[Current state](#current-state) describes what remains.

### Prove behavior from the outside

1. An independent end-to-end suite runs the real Server, Worker and CLI. It
   depends on no internal Azami crate and judges only what a user or an
   agent can observe.
2. The suite covers starting a Team, adding a Member, leaving a seat,
   delivery, reading, restarts, conversation changes, replacement, failure
   and closing. Delivery passes when the body enters the intended
   conversation exactly once. A Ledger record alone is not proof.
3. Reproduce a defect in a failing test before changing product code, also
   when it was seen in real use. Record what happened, reproduce the same
   symptom, then find the one place that owns the decision and fix it there.
   Until the symptom is reproduced, keep investigating and leave the product
   unchanged. When a defect depends on the order of events, test the orders
   together instead of adding the one order that failed.
4. The suite is a local command. Run it before integrating a change to
   window identity, seats, delivery, Receipts, restart or replacement.
   It stays out of GitHub Actions and the everyday workspace check, which
   only compiles and lints it.
5. Tests, fakes and launchers for a host stay inside that host's plugin.
   The shared harness names no host. See
   [ADR 0018](0018-keep-azami-independent-of-host-plugins.md).
6. Scenes name no agent. Adding an agent to the suite takes one file and
   one registration. An unsupported action is declared with its reason and
   reported as skipped.

### Define a working Team

A Team works when all of the following hold. A correct listing alone is not
enough.

1. **Membership.** Every current Member appears once, in the same seat and
   conversation. No unused seat or half-created Team remains.
2. **Messages.** The coordinator and a Member can write to each other, and so
   can two Members. Each body enters the intended conversation exactly once
   and no other conversation.
3. **Tasks.** The coordinator creates a Task, the Member receives it once and
   reports progress and a result, the coordinator receives both, and closing
   the Task removes it from the open list.
4. **Clear outcome.** The sender sees the outcome of each delivery. Nothing
   stays unknown or waiting after the recipient has read it.
5. **Separation.** Nothing addressed to another Team or to an earlier Team in
   the same window enters the conversation. Records of a closed Team stay
   readable.

The suite implements this definition once, and every scene calls it. A Team
must work after it starts, after a refused command, after a restart or
replacement, and after a Team is closed and another starts in the same shell
or host window. A neighboring Team must keep working throughout.

### Decide each fact in one place

Azami makes three decisions. Each has one owner.

1. **Who is this window?** Which conversation runs in it, or why that
   cannot be verified.
2. **Whose seat is this?** Which Member of which Team holds it.
3. **Where does this delivery go, and what became of it?**

A Member's seat follows a new agent opened in its window when all of these
hold. The earlier agent is known to have ended in the same terminal. The new
conversation is the only one in the foreground there and is not visible
anywhere else. Neither the window nor that conversation holds another seat.
Without proof that the earlier agent ended, the seat waits. An agent started
from inside another never takes its seat, and an earlier conversation that
returns elsewhere does not take it back. The kind of agent does not matter.
Coordinator seats keep their own continuation rule.

A window can be seen both as a terminal and through a host plugin. It keeps
the address that was published first while its agent runs, because its seat
and deliveries continue there.

When that agent has ended, the seat moves to the verified window where the same
conversation was reopened, without waiting for the host plugin to list it. In
the rare case that two windows reopen one conversation and only one can be
verified, the seat moves to that one, once. This includes a coordinator. Close
the window you do not need, and the seat follows the one that is left.

Other code receives the answer and never works it out again. An answer that
is still pending differs from one that was checked and remains unknown.

Rebuild the inside around these decisions, one at a time and in this order.
The same scenes pass before and after each stage, and the code it replaces
is deleted within that stage.

### Close a defect with its cause

Close a defect when its record says why it happened and why the tests missed
it, the shared tests cover that kind of event or rule, and the owner of the
decision holds the fix. When a report matches a known kind, add its trigger
to the suite and fix the kind.

### Define each agent once

1. One standalone package, `packages/agent-runtime`, owns every agent
   definition and the procedures that differ between agents, with one
   module per agent. It depends on no other Azami crate.
2. Other code asks for a capability and never branches on an agent name.
3. Settings such as environment variables, locations and limits belong to
   `packages/config`. Other code receives resolved values.

### Remove guards that protect nobody

Keep a guard only when one sentence can name who it protects and from what
harm. Duplicate input, delivery to the wrong recipient, a damaged Ledger and
leaked credentials qualify. Check a fact in one place. Remove the rest once
the end-to-end suite covers the behavior.

### Keep the command line as it is

The commands, arguments and output are settled. Refactoring preserves them.
Correct an answer only when it is wrong.

## Current state

The suite, the agent package and the guard removal are in progress. New
features wait until they are done. Refactoring starts after the suite covers
adding, leaving, restarts and host behavior.

## Consequences

- A change to the foundation takes one more local check before integration.
- Adding an agent touches its definition, its module, its registration and
  its end-to-end file.
- Refactoring can delete branches because the observed behavior is covered.
