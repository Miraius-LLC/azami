# Design

Keep the dedicated launcher's ownership in Azami. A private, launch-owned
local registration identifies its App Server, terminal client and
explicitly resumed conversation. Reuse the controlling-terminal identity,
process generation, socket peer and loaded-thread checks. The explicitly
resumed thread must be the only loaded conversation available to the TUI.
Codex's own thread-title helper does not count as a selectable conversation.
Other loaded threads, pagination or an unreadable helper leave the route
unverified. Treat a record
as a locator until these facts agree. A fresh or unverified conversation
does not inherit the original conversation's route.

The Worker publishes the verified terminal as an ordinary observed target.
It uses the existing native route for the same observation and checks the
original window and thread before steer. A launch already observed through
a terminal plugin keeps that target. The launcher stops publishing the
registration when the launch ends. A Worker restart revalidates live
registrations using the same paths. The runtime Receipt socket, Worker
credential directory and normalized Server origin select one private
registration directory. Launches, observation, Member commands and
Receipt hooks share that scope. A launch without a resolved Worker
origin runs without publishing a native seat target.

Use the same endpoint for the active-turn query and steer. Keep the
existing input-unknown recovery and queue rules. Ordinary HandOff also
uses the dedicated listener when a verified window owns one. If
revalidation fails, defer the attempt without sending input to the shared
App Server. Herdr distinguishes ordinary and dedicated Codex launches
from foreground process arguments before checking the dedicated socket.
A missing path cannot turn a dedicated launch into an ordinary one.
An explicit remote endpoint outside the verified listener for that
window also leaves input deferred.
Record pickup from a verified hook for the original thread. Never
replay queued bodies to a different listener. No wire or Ledger changes
are needed.

A launch-only migration applies when a window is idle and has no draft.
It must prove both conditions at the terminal host. Unsupported or
inconclusive inspections leave the window alone.

## Moving existing launches

A rollout can record the original verified thread ID and schedule
`azami agent create codex -- resume THREAD` at the next ordinary shell launch
in the same terminal. Start only after the original process has exited
and the shell is ready for a managed launch. Keep the original thread ID
and use the existing seat operation if the terminal identity changed.
No queued input is copied during the move.

Replacing a still-running TUI requires its own idle and empty-draft proof
at the replacement boundary. An idle thread or an old terminal snapshot
alone leaves the window pending. This change supplies the native route
for future launches and does not add a TUI restart or draft-inspection
command.
