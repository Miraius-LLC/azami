# Claude delivery deferred at session selection in the development deployment

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review found this necessary and deferred it.

## Observed evidence

- The development Worker journal shows `agent_session_mismatch`, stage `selection`,
  at 22:09:51 and 22:10:15 JST on December 14, 2026. Both lines are from the
  same Worker process, started at 21:55:41 with build `5d9f806`. The diagnostic
  does not contain an offer, Team, Task, pane or session identifier, so these
  two lines cannot independently be assigned to particular attempts.
- A read-only lookup through the socket configured for that Worker returned
  pane `example-pane-id`, label `example-pane`, with Herdr source `herdr:claude`
  and session prefix `session A`. The pane had exactly one foreground Claude
  process. Its Claude session registry entry had the matching PID and session
  prefix `session B`. The full session strings differed. This is a current
  observation, taken after the journal events. Only session prefixes and the
  PID equality were retained. The other two panes' successful deliveries
  were reported by the coordinator, rather than correlated to journal entries.
- I did not read the persisted Team seat or Delivery row. The data available
  does not establish when the two session identities diverged, whether the
  process resumed or switched conversations, or whether Herdr retained an
  earlier session report. Two simultaneous foreground Claude processes are
  not needed to explain the observation.

## What the Worker compared

1. The server copies the destination pane and stored seat session into the
   Delivery offer (`apps/server/src/run_commands.rs:513–527`). Herdr's
   observed binding encodes source, agent and session value
   (`plugins/herdr/src/observation.rs:199–225, 339–342`).
2. Before native route selection the Worker requires a single native
   identity for the offer's pane and a binding equal to the offer's session
   (`apps/worker/src/delivery.rs:569–586, 826–863`). A different seat binding
   produces `binding_mismatch` at this step. The reported Linux
   `agent_session_mismatch` at selection indicates the offer passed this
   initial check, so at that instant the seat binding agreed with the
   Worker's first Herdr observation. This is a code-based inference, not
   an independent read of the stored seat.
3. In the Linux Claude branch the host finds the single foreground Claude
   PID and obtains a fresh Herdr native session for the target. It finds the
   process's messaging socket and verifies the PID-specific Claude registry
   record. After checking PID, socket path and file provenance it rejects
   a registry session different from that Herdr value as
   `agent_session_mismatch` (`plugins/herdr/src/worker.rs:106–132, 298–347`).
   This occurs before input admission or sending
   (`apps/worker/src/delivery.rs:881–895, 927–966`). The current observation
   reproduces the identity difference without submitting anything.

## Automatic recovery

The Worker build contains the automatic recovery implementation
(`4856a79` is an ancestor of `5d9f806`). For a normal first offer this route
failure is reported durably as `no_eligible_native_route`, not with the
specific journal reason (`apps/worker/src/delivery.rs:40–58, 942–959`).
A compatible server can schedule a read-only recovery check for that
pre-admission deferral if the open Task, generation and original
destination are unchanged and non-submission is provable. Recovery must
also revalidate the observed binding and establish a usable route before
recording a successor attempt
(`domain/formation/src/run/recovery.rs:60–127, 145–155`;
`apps/server/src/workers/registry/recovery.rs:231–271`).

If the mismatch clears before such a check escalates it, that delivery may
recover automatically under those conditions. If a recovery check itself
observes the mismatch, the Worker reports `BindingChanged`; the server
projection makes this `blocked / binding_changed` and excludes it from
further checks. Fixing the window later will not by itself requeue that
blocked attempt. A recorded before-input `SessionMismatch` after
admission is also excluded as recovery proof. The journal alone does not
show whether this particular delivery is still waiting or already blocked
(`apps/worker/src/delivery.rs:927–940, 1381–1390`;
`domain/formation/src/run/recovery.rs:19–28, 60–72, 102–120, 235–247`).

## Visibility and next step

The owning Operator can inspect the affected Task and Delivery with
`azami team show --operator --team 'TEAM_ID' --json`.
Check `result.latest_delivery_deferral` and the matching entry in
`result.delivery_recovery` for state, reason, attempt and next scheduled
check. I did not invoke this against the running server. On a first
deferral the CLI shows the generic route reason and suggests
`azami pane list --json`; a blocked recovery renders a generic binding
change and directs the reader to incoming work. Neither identifies the
Herdr/Claude disagreement, and an apparently ready pane does not prove its
native route is usable (`apps/cli/src/formation.rs:399–415, 551–571,
648–710, 741–757`; `locales/en.ftl:110–113, 463–470`).
A useful follow-up is to retain the redacted mismatch category across the
Worker/server boundary, provide a specific next step on `team show`, and
distinguish waiting from blocked. Until the authoritative Delivery state
has been checked, a missing reply is insufficient evidence to resend.

No file other than this note was changed. No build, test, commit or push
was performed. The development observations used read-only queries.

## Addendum: coordinator's conversation ID and source of truth

The coordinator reports seeing Claude conversation prefix
`session C` while Herdr reported `session A`. This adds a third
observed or reported value. At the prior read-only snapshot, the registry
record for the single foreground Claude PID said `session B`. The
coordinator's value is not yet correlated to that PID, the same observation
time or the same registry. Treat the three values separately. The development deployment
Herdr executable reports version 0.9.5; the installed hook revision and
the specific historical hook event were not verified.

[Claude Code's hooks reference](https://code.claude.com/docs/en/hooks#sessionstart)
documents a session-bearing event on startup, resume and after compaction
(among other sources). [The session guide](https://code.claude.com/docs/en/how-claude-code-works#resume-or-fork-sessions)
explains that resuming the same conversation preserves its ID, while
forking creates a new ID. Compaction or resume in the conversation
history alone does not establish an ID change.

Herdr stores the most recent accepted session reference for the pane.
Its published Claude integration reports identity through a SessionStart
hook, separately from screen-based lifecycle detection. If a new
session's event never reaches the correct pane/socket or the report is
ignored, lifecycle detection can still show a working Claude while the
prior reference stays in place. The upstream hook exits if the pane/socket
environment or session ID is missing, or for irrelevant events and
subagents. A socket failure can also pass without surfacing an error.
The hook matcher can exclude an event, including when the installed
integration and Claude versions differ. Those are conditions to check,
not established causes in the development deployment.
[Herdr integration documentation](https://herdr.dev/tui/docs/integrations/#claude-code)
and [upstream hook source](https://github.com/herdrdev/herdr/blob/master/src/integration/assets/claude/herdr-agent-state.sh).

A different value can also reflect a wrong reporter rather than a stale
one. [Herdr issue #672](https://github.com/herdrdev/herdr/issues/672)
documents this for a nested resume on an older version. That historical
report does not establish that the same path remains possible on 0.9.5
or occurred in the development deployment. The evidence needed for this incident is the relevant
SessionStart source, ID prefix, pane and report outcome correlated with
the foreground PID and its registry record at the same instant. No hook,
transcript or pane contents were modified to collect this evidence.

For Azami, the recorded seat is the authority for who may receive the
Task. Herdr supplies the current pane binding used to recheck that seat.
The validated Claude registry for the foreground PID and socket is the
evidence for the process's current native delivery address. Authorization
and address must both agree before input. A verified registry can show
that the current process disagrees with the seat without granting
authority to send to the registry's session. Keep delivery blocked on
disagreement and expose the specific reason. Correct the Herdr observation
through its authorized integration and recheck the existing seat. If
the intended conversation actually changed, use an explicit authorized
seating operation before any new delivery decision. A registry-only or
manually supplied ID must never silently replace the stored binding.

## Caller session and inherited pane context

A separate CLI incident concerned selecting the acting seat. Claude Code
2.1.348 was run with a disposable home and a loopback mock API. In its
initial session a Bash tool saw a `CLAUDE_CODE_SESSION_ID` matching the
`SessionStart` hook. The Bash process had a Claude ancestor, but the
process ancestry did not identify its conversation. The
[Claude Code environment variable reference](https://code.claude.com/docs/en/env-vars)
documents the Bash and PowerShell variable.

In Herdr 0.9.5, two disposable panes had different session IDs registered.
Running `claude --resume` for the first conversation from the second pane's
shell produced a `SessionStart` event with the first conversation's ID and
the second pane's inherited `HERDR_PANE_ID`. The probe recorded the hook
without forwarding a session update to Herdr, so the second pane retained
its earlier observation. This reproduced the disagreement with real
processes. Whether the normal Herdr hook updates the observation in time
in the reported environment was not tested. The resumed Bash environment
was also not measured in this fixture.

Before the fix, CLI Member binding resolved the selected pane's unique
Herdr observation and used that session for the seat request without
comparing a Claude caller session. The CLI now checks a supplied caller
session against that same observation before asking the Server for Member
authority. It neither searches for another seat on disagreement nor
changes the trusted OS-user boundary.
