# Worker observation gaps and Team command refusals

A seated command's shared entry authenticates the enrolled Worker credential
and checks the locally observed pane and session against a Ledger placement.
Execute uses a Member principal built from that placement. The bearer identifies
the registered Node without granting the Worker the Member's authority.
[Shared entry](../../apps/server/src/workers/formation_entry.rs)

## What the observations establish

In the reported replacement window, the recorded CLI exits include 17
`team_actor_required` responses and one `client_member_credential_rejected`
response. An isolated Server, Worker, and CLI reproduced the first response
when the Worker reported the pane with no session and the CLI still observed its
previous session. The generic Connect permission-denied classification explains
exit 6. Disconnecting the Worker between Prepare and Execute reproduced
exit 15. The isolated fixtures also check recovery and a confirmed different
session. [Process tests](../../apps/azami/tests/shared_entry_compat.rs)

On December 17, 2026, both compared Claude Code panes had the same session in
Herdr and in the registration of the foreground Claude process. Both registered
socket paths resolved to the corresponding open, user-owned socket. The Server
listed both panes as current and eligible in twelve consecutive read-only scans.
This confirms current observation, so it does not explain a persistent refusal
in the affected process. No invocation from that process or RPC trace from
its refusal was available for comparison.

The investigator's own seat could use `member show` and `pane list`, while
`team list` returned exit 6. The directory requires a verified coordinator
seat to enumerate Teams owned by that seat's Operator. The investigator held a
Member role without that authority. This is a separate way to obtain the same
public code from a correctly authenticated Member.
[Team directory authorization](../../packages/application/src/team_directory.rs)

## When a pane can have no reported session

For Claude, a Herdr snapshot is a starting point. The Worker checks the
foreground process, Claude registration and, where available, the native
socket and peer. A cold observation can retain a corroborated session without
a listening socket under the continuity-only rules. A missing or contradictory
registration, an unresolved foreground check or a check skipped or interrupted
by the shared or per-pane budget leaves the pane in the snapshot without
verified session evidence. The next reconciliation prioritizes changed provider
facts or resumes after the budget cutoff. Losing the Herdr session report alone
does not explain a missing identity when the foreground registration and
native socket independently verify the same process.
[Claude observation](../../plugins/herdr/src/observation.rs),
[foreground validation](../../plugins/herdr/src/worker.rs)

The recovery keeps these evidence rules. Before write admission, a verified
original placement with a missing observation can receive an explicit safe
retry. A confirmed different session remains a refusal. A lost or ambiguous
write response still calls for reconciling the original Command ID.
