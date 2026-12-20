# Claude Code 2.1.351 spare attachment and seat identity

A terminal client, a PTY host and a Claude conversation can be three
different processes. A secure native socket identifies the conversation
process. Azami still needs evidence that a particular terminal client is
attached to that conversation.

## Isolated launch results

The macOS fixture used the installed Claude Code 2.1.351 binary, a
separate home and Claude configuration per condition, private PTYs and
a loopback model stub. Outbound network access was limited to loopback.
No Herdr, production configuration, account credentials or terminal
composer input was used. A native prompt on the scratch messaging socket
created the transcript for the resume tests. The fixture compared the
launched process and TTY, Claude's PID registration, process ancestry,
and Unix socket peer PID and UID.

| Condition | Observed terminal and conversation |
| --- | --- |
| New configuration, plain `claude`, then `--resume` while A was live | Each launch registered its own terminal PID with kind `interactive`. Its messaging socket peer matched that PID. No daemon was observed. |
| Explicit `--bg` established a daemon, then plain `claude` and `--resume` | Both ordinary terminal launches still registered their own PID on the terminal TTY. |
| Daemon present, resume after the source process exited | The resumed session again registered the new terminal PID. |
| Explicit `--bg` followed by `claude attach` of the job | The client and registered conversation had different PIDs and TTYs. The conversation was a `bg-spare` child of `bg-pty-host`, and its registry row was kind `bg` with a matching job ID prefix. The attach client's PID did not have a registration for that same session. |

The last row reproduced the detached topology. The plain-launch and
resume cases did not reproduce the launch selection reported on the
affected workstation. A running daemon was insufficient in this
fixture. The fixture did not use live rollout settings or account
credentials, so it cannot establish whether the reported selection
depends on either, or predict which other terminals will encounter it.

## Which process a socket identifies

For an explicitly attached background session, a connection to the
registered messaging socket returned the conversation PID and same UID.
A separate connection to the fixture `.pty.sock`, with no data sent,
returned the PTY host PID and same UID. The `.claim.sock` appeared in
the spare's arguments but was absent from the filesystem after claim.
The client's open Unix socket names did not expose either of these paths
in the sample. Its command line carried a job handle for the explicit
attach. The registration exposed the conversation PID, session ID,
messaging path and job ID, without an attach-client PID.

The kernel peer checks give process identity at each endpoint. They
cannot establish which terminal client owns or is using that endpoint.
A job ID in argv, a pathname in the process list, shared UID or a
user-owned registration cannot substitute for that missing relation.
The sample found no supported, verified client-to-conversation binding.
It did not inspect claim credentials or try to reuse a spent claim
socket. A provider contract for a live attachment would need to bind
both process generations to the same session or job and invalidate
that relation on detach, replacement or reconnect. Existing peer checks
can then verify the actual input or hook endpoint.

## Effect on Azami at a74fad89

The fixture above exercised Claude and kernel observations. The
following product effects are from reading the source at `a74fad89`.

| Entry | Current check and effect with a detached conversation |
| --- | --- |
| Worker observation and seating | The [Claude resolver](../../plugins/herdr/src/worker.rs#L512) selects the pane's foreground PID, reads that process's registry, and checks the socket against that PID. A detached spare's row does not belong to the terminal PID. [Observation](../../plugins/herdr/src/observation.rs#L372) clears the Claude session when the resolver fails. The [picker](../../apps/server/src/workers/registry.rs#L755) then supplies no eligible revision for new seating or rebind. |
| CLI author identity | [Member configuration](../../apps/azami/src/main.rs#L1933) requires the pane context and captures `CLAUDE_CODE_SESSION_ID`. The CLI resolves the pane's session and compares it with that marker before using the verified binding. A missing pane context or observation stops resolution. A different observed session stops at the [caller comparison](../../apps/azami/src/main.rs#L2114). A marker inherited by a Bash child of the spare cannot repair the missing pane association. |
| Native delivery and admission | [Native socket resolution](../../apps/worker/src/delivery.rs#L1773) uses the target's verified current identity, and the Server requires a [current input-eligible revision](../../apps/server/src/observations.rs#L200). A reachable spare socket alone cannot accept an Azami Delivery for the terminal's old binding. A continuity-only observation cannot authorize new input. |
| Hook Receipt and managed launch | The [Claude Receipt peer check](../../plugins/herdr/src/worker.rs#L635) can walk from a local hook caller to a registered ancestor, including the conversation process if the ancestry and session match. That can corroborate a Receipt against its original admission. It does not prove attachment, create a placement or grant CLI authority. The [managed launcher check](../../apps/azami/src/managed_claude.rs#L517) still expects its verified direct child to be foreground for the target. |

## Disable controls

Anthropic documents `CLAUDE_CODE_DISABLE_AGENT_VIEW=1` and the equivalent
`"disableAgentView": true` setting for disabling background agents,
Agent View and the on-demand supervisor. In separate disposable
configurations both rejected the explicit `--bg` control and plain
launch and resume still registered the terminal PID. This makes them
candidates to try for a new launch after isolating the current job; it
does not establish that either reverses the reported ordinary-launch
selection or changes an already attached session. The broader
`CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` did not suppress the explicit
`--bg` control in the fixture. It governs tool backgrounding.
[Claude Code environment variables](https://code.claude.com/docs/en/env-vars)

## Consequence for continuation seats

Keep the unmarked-use rule, per-Team conflict handling, writer fence
and Receipt rules in `claim-continuation-seat` (`fe662b8d`). Revise the
provider boundary before treating a detached ordinary launch as a pane
seat. Model the verified conversation endpoint and its current client
attachment separately. A background session can have its own WorkerHost
target, with hook caller ancestry under that session and a current native
peer. To use a terminal target, require a provider-verified live
attachment from its client to the exact conversation generation. Do
not equate the foreground process with that generation for an attached
client. A change of attachment is not by itself a lineage fork or a
reason to replay Delivery input.

An existing pane seat can follow a verified continuation only if its
previous binding and the new provider target can be linked by the
normal lineage evidence. If the first observation already lacks a
trusted pane-to-conversation association, keep that pane ineligible
rather than inferring authorization from a spare's registry or
relabeling it as a new conversation. Qualification needs the same
ordinary startup shape, an explicit attach control, and real Worker
and CLI tests for seating, Execute and native Receipt. None of those
product tests ran in this process-only probe.
