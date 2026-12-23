# Windows manual workflow acceptance

The manual Task and Result round trip passed on Windows with the production
Azami MCP adapter and a scripted Codex App Server. The real Codex turn did not
complete the MCP round trip. Automatic delivery to the Windows window remains
unqualified.

Both Azami binaries were built from
`ece06c65050610916c6a5f084bd1dd3214873b00`. The Windows 11 x64 Worker ran in
a standard user's interactive logon with Herdr 0.9.5 and Codex CLI 0.180.0.
The coordinator and HTTPS Server ran on macOS against a disposable SQLite
Ledger. A reverse loopback tunnel connected the Windows Worker to the Server.
Both profiles used isolated Azami configuration and the private CA for that
origin. The real Codex process used a loopback Responses fixture and an
isolated Codex profile. No external model calls were made.

| Scenario | Expected | Observed | Outcome | Evidence file |
| --- | --- | --- | --- | --- |
| Start without credentials | Refuse and show how to enroll. | The interactive Windows profile returned `client_authentication_failed`, exit 12, with the registration guidance. | Pass | `worker-1-console.log` |
| Approve `worker join --code` and start a Worker | Verify the private CA, finish approval, and connect with the saved Worker credential. | The local administrator approved the Windows request. The Windows terminal displayed registration ready and the Worker connected. | Pass | `windows-enrollment.log`, `worker-1-console.log` |
| Expire a replacement approval code | Reject an unapproved replacement at its original deadline and preserve the current enrollment. | The requester returned `enrollment_code_expired`. The same profile started another Worker using the existing enrollment without another approval. | Pass | `expiry.log`, `worker-restart.log` |
| Initial Windows seat through the CLI | Resolve a unique, current pane label that the terminal adapter reports. | Herdr showed the assigned label. Azami showed a current, seat-ready Windows pane with a null label. The label-based create command refused the request with exit 2. | Fail | `cli-seat.json`, `observed-test-panes.json` |
| Initial seat through the Server | Accept the selected Windows owned launch and its current binding revision. | The isolated Operator used the same seating RPC as the picker, and the Server recorded both seats. The human picker UI was outside this run. | Pass | `seat-rpc.log`, `team-created.json` |
| Real Codex window and turn | Keep the owned conversation and expose its scoped MCP tools. | The launcher reached conversation ready. The first run later lost the Worker relay and returned to the shell. A new bound launch sent a model request without tool definitions. An explicit `task_list` request returned `unsupported call`, including with the fixture directory marked trusted. The Windows client or fixture contribution to the tool failure is undetermined. | Fail in this environment | `windows-owned-first.log`, `model.log`, `real-codex-log.txt` |
| Create a Task | Record one Task and preserve its ID while the destination cannot receive automatic input. | The coordinator created one Task. Windows automatic delivery was deferred, and the same ID survived rebind and Server restart. | Pass for recording | `task-create.json`, `rebind.json`, `team-after-server-restart.json` |
| Send a Message | Record the addressed body and report the absence of automatic delivery. | Both independently sent Messages appeared in sent history with their body preview. The writes reported held, and sent history reported suppressed. Neither body was observed in the Windows Codex window. | Recording passed; Windows reception unverified | `message-send-first.json`, `message-send.json`, `message-sent.json` |
| Manual MCP Task list with the scripted App Server | Return the Task assigned to the rebound Windows Member. | The real Windows stdio MCP adapter returned the expected Task ID, summary, and acceptance criterion. | Pass with scripted App Server | `scripted-launch.log`, `scripted-mcp-list.log` |
| Manual MCP Result and coordinator Report read | Persist one Result for the same Task, return its ID, and let the coordinator read and close it. | The tool returned a Report ID. The Task history contained exactly one Result with that ID, the intended Windows Member, and the expected body. The coordinator closed the Task. | Pass with scripted App Server | `scripted-mcp-result.log`, `task-history.json`, `task-close.json` |
| Worker restart | Start with the existing enrollment and restore the seat explicitly for a new owned launch. | A new Windows Worker process connected. The coordinator rebound the same pane to the new launch and retained the original Task. | Pass | `worker-restart.log`, `rebind-real.json` |
| Network cut and restore | Lose the isolated route, withdraw old launch authority, and reconnect the same Worker when the route returns. | Removing the tunnel closed the Windows socket and the old owned conversation. Restoring the route produced `worker_reconnected` and an established connection in the same Worker process. | Pass | `network-down.log`, `network-up.log` |
| Server restart | Reopen the same Ledger, become Ready, and reconnect the Windows Worker. | The replacement Server reported Ready. The same Windows Worker process reconnected, and the Team showed both seats and the original open Task before the Result was recorded. | Pass | `server-1.log`, `server-2.log`, `server-restarted-ready.json`, `server-restart-worker.log`, `team-after-server-restart.json` |

The public record uses evidence filenames. The run report carries the private
log location. The Windows service manager, a release ZIP installation, and a
normal authenticated external model account were outside this run.

See the [Windows Worker walkthrough](../architecture/agent-and-shell-integration.md#try-the-installed-windows-worker)
for the human picker workflow and the [native Windows decision](../adr/0016-native-windows-worker.md)
for the distinction between manual tools and automatic delivery.
