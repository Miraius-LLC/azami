# Changelog

> See the Git history for older details.

## Unreleased

### Upgrade

- **Start v0.0.3 with a fresh Ledger.** Keep the previous database, binary,
  and configuration for rollback. Install matching Server, Worker, and CLI
  builds, enroll each Node over HTTPS with an approval code, and restart
  any running managed Worker after upgrading. Follow the
  [cutover guide](docs/operations/upgrade-v0-0-3.md).
- **Update scripts and Formation files.** Use the Team, Member, Task, and
  Message commands and rename the Formation table to `[task_defaults]`.
  See the [command and JSON migration](docs/operations/upgrade-v0-0-3.md#4-install-matching-v003-builds).

### Teams and windows

- Team closure notices still reach the original conversation if its pane number changes.
- The next Worker heartbeat can recover a native window-closure notice without delaying other Workers while the seat is checked.
- Restore the coordinator's seat when the same live conversation moves to a new window and the old address is gone.
- Recover a Member at a new window address without moving its seat away from a live conversation.
- Skip already seated windows when choosing the only available window for a Member addition.
- Show retained Member observations as stale while the window cannot be checked.
- **Find and seat Members in named Teams.** Use the CLI or the Herdr Picker
  to select an unambiguous window label or a window ID. Team status shows
  seats, open Tasks, and unresolved delivery. Herdr discovery can wait for
  an initial observation and keep verified windows during temporary gaps.
- From a registered Node, Team summaries and lists open faster before you take a seat, even for Teams with long histories.
- The Herdr Picker identifies already seated windows and directs you to the Team coordinator’s window to add Members.
- The Herdr Picker can show available windows when the Team lookup times out.
- **Recover verified seats.** Claude Code seats can survive temporary-file
  cleanup and follow a verified `/clear`, resume, or Herdr restart. Use a
  window ID for an explicit move across Nodes and the original Command ID
  to look up an uncertain move. See [conversation recovery](docs/seated-run-commands.md#switching-claude-code-conversations).
- Looking up a saved Member move also recovers the result when the move deferred a pending Task offer.
- **Open Codex for seating on macOS and Linux.** Use
  `azami agent create codex` to open or resume a managed conversation.
  An eligible Herdr window can receive its first Task or Message. Open
  Codex directly to use a named profile. See [seating](docs/getting-started.md#open-codex-for-seating).
- Teams still receive window-closure notices when another Team's history is
  unreadable or its mailbox is full. A later complete observation retries
  notices that could not fit.

### Tasks and Messages

- Reconnecting a Worker no longer reissues a Report failure notice after the Report's start or handoff is confirmed.
