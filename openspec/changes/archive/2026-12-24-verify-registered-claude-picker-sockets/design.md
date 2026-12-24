# Design

## Context

The macOS Herdr-backed Worker observation locates the default PID socket before
reading the process registration. Without that socket the observation can retain
continuity, while the ordinary terminal path can verify the registered socket.
The mixed observer then receives only one verified process generation and cannot
reconcile the two rows.

## Goals / Non-Goals

**Goals:** Qualify a registered custom socket and feed the resulting existing
process and conversation evidence into window selection.

**Non-Goals:** Introduce a new Picker heuristic, change Herdr's terminal
contract, or change discovery of additional Claude configuration directories.

## Decisions

- Keep the default socket lookup. When it yields no path for the recognized
  foreground Claude process, use the path in its current registration. Reuse
  the existing registration and socket validation, kernel peer check, and
  foreground and registration rechecks. Confirm the same socket file after
  connection. A failed peer or identity check provides no positive evidence.
- Pass the verified PID, process start generation and conversation to the
  existing mixed observer. Apply its existing representative and ambiguity
  rules. The Herdr pane label and its reported session alone carry no authority.
- Exercise the existing mixed observation path with real Claude Code in isolated
  PTYs, a temporary configuration and a disposable Server and Ledger. Use the
  fixture's registered custom socket and validate the exact set of eligible rows.
  Check the previously missing configuration-directory observation separately
  once its change is in the integration branch.

## Risks / Trade-offs

When the default socket is absent, the registration points to a path that may
disappear or change during observation. The existing file, peer and foreground
rechecks prevent such a path from becoming positive evidence. A missing listener
may still leave the pane pending under the existing continuity rules.
