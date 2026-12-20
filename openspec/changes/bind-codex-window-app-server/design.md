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
- Use the opt-in command to keep the launcher and guardian separate.
  The guardian reads the owner's stream itself so cleanup needs no
  separate EOF watcher. The default shell command remains unchanged.

## Risks / Trade-offs

- The dedicated process overhead was about 403–422 MiB for 28 idle
  windows in the local fixture. Keep one App Server per opted-in window.
- Only the live foreground pane can identify a dedicated launch.
  During observation transitions, use existing deferral handling.

## Foreground launch command

Use `azami agent run codex -- <arguments>` in a foreground terminal. The
outer Azami process gives the terminal to a private guardian process
group. The guardian starts the App Server and TUI as siblings and watches
the parent's control stream itself. The launcher waits for guardian
termination without reaping its process group leader, so it can stop its
own group if the guardian dies. Either surviving Azami process can remove
the private socket. The dotfiles wrapper can call the opt-in command
later while preserving the user's arguments.
