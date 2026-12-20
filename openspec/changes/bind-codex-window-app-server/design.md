## Context

The Worker already checks the offer's window and native session before
submission. Its default Codex endpoint belongs to the Worker's profile.
The dedicated setup runs the local TUI and App Server as sibling
processes under a window launcher.

## Goals / Non-Goals

Keep a single input path per attempt, confine local endpoint discovery to
the verified window, and preserve the current seat authority.

## Decisions

- Herdr resolves the foreground Codex client, then reads its live process
  arguments for the dedicated launch convention. The socket is a hint
  within an owned, mode-0700 launch directory named `azami-codex-*`
  with the listener name `app.sock`. The Worker verifies the Unix
  peer and the live shared parent and process generations before talking
  to it. It checks the destination thread on that connection and
  reuses the existing pre-write window and session checks. Heartbeats wake
  read-only reconciliation for a window once its dedicated socket returns,
  independently of the default profile listener.
- No dedicated launch convention means existing delivery. A recognized
  dedicated launch with a missing or mismatched peer or thread reports
  non-submission through the existing outcome path. After possible input,
  only reconcile the original attempt. A replacement connection must
  establish the destination again.
- Keep one command by providing the launcher with Azami in a later change.
  A private directory for each invocation prevents collisions. A guardian
  starts the TUI and App Server as siblings. An EOF watcher observes a
  pipe whose write end exists only in the outer launcher. On launcher loss
  it signals the guardian, which stops and reaps its children and removes
  their socket. The isolated macOS fixture killed the outer launcher with
  SIGKILL after the real TUI was ready and observed both children exit
  and the socket disappear. Keep the current dotfiles command unchanged.
  The next launch change should also test interruption during startup and
  guardian failure, and choose the appropriate platform cleanup primitive.

## Risks / Trade-offs

- The dedicated process overhead was about 403–422 MiB for 28 idle
  windows in the local fixture. Keep one App Server per opted-in window.
- Only the live foreground pane can identify a dedicated launch.
  During observation transitions, use existing deferral handling.
