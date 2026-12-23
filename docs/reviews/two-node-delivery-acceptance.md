# Two-node delivery acceptance

Azami `ece06c650` delivered Messages in both directions between two
macOS machines, delivered a Task and its Result, and recovered queued
delivery after a Worker restart and after a Claude conversation change.

## Setup

Built one Azami binary from the starting `origin/develop` revision.
Both machines ran that build, Herdr 0.9.5, and Claude Code 2.1.357.
One disposable SQLite Server served HTTPS with a private CA. A
loopback-only SSH forward made the same origin available on the second
machine. Each Worker had its own enrollment, XDG directories, and
Herdr session. Each Claude process had a separate configuration and the
second used an alternate `CLAUDE_CONFIG_DIR`. A local synthetic model
produced deterministic turns. The trial used no external model or
production Server, credentials, or panes. The Worker and Claude trials used
private homes. The Operator control used the normal macOS home with private
XDG directories and a fresh loopback origin.

The test used Claude's explicit PID socket path in the default macOS
socket directory. The Receipt hook and the CLI took their runtime
directory from the private Worker profile. The initial fixture
incorrectly moved the Claude socket into the private runtime directory.
That configuration received `team_actor_required`; a fresh fixture
with a verified default-directory socket on each machine created the
two-seat Team with Worker authority.

## Scenarios

| Scenario | Expected | Observed | Status | Evidence in the private run |
| --- | --- | --- | --- | --- |
| First Operator enrollment | The requesting CLI can read back the saved credential after administrator approval | The private-home fixture returned `operator_credential_save_unconfirmed`. A fresh trial with the same build, normal home, and private XDG directories reported registration complete. `config explain` selected `protected_file` at the trial origin; `team list --operator` succeeded. | Passed with the documented isolation | `enrollment.log`, `approval.log`, `source-observed.json`, `team-list.json` |
| Worker enrollment and Team creation | Two registered Nodes; one Team with a seat on each | Both Workers connected under different Node IDs. The coordinator created a Team containing both Claude panes using the enrolled Worker path. | Passed | `server.log`, `action-create.json`, hook logs from both Nodes |
| Message in each direction | One native input on the receiving Node for each send | Each body appeared once in its recipient's `UserPromptSubmit`. The Server recorded `direct_delivery_started` for both Delivery IDs. | Passed | `action-message.json`, `action-reverse.json`, `hooks.jsonl`, `server.log` |
| Task and Result | Task body reaches the second Node; Result body returns to the first | The Task and matching Result each appeared once in the intended Claude prompt stream. Each write returned exit 0. | Passed | `action-task.json`, `action-report.json`, `hooks.jsonl` on both Nodes |
| Herdr picker | The seated pane shows its Team and Role in its workspace | Herdr invoked the popup entry point. The split placement rendered the connected Worker, one local candidate, the coordinator Role, and the two-seat Team. No picker mutation was exercised. | Read-only check passed | `picker-screen.txt` |
| Claude `/clear` in the alternate configuration | The old seat remains until qualifying input; after that the same pane can receive pending delivery | The clear hook reported a new UUID in the same pane. Before a fresh foreground prompt, the original body was absent and the sender received one notice asking it to leave the Message pending. After one ordinary prompt, the original Delivery ID started and the body appeared once under the new UUID without a second send. | Passed | `clear-before`, `clear-after`, `hooks.jsonl`, `server.log` |
| Sixteen concurrent Messages | Sixteen unique Messages, each delivered once | Sixteen successful writes and sixteen unique Message IDs. Receiver hooks recorded sixteen bodies, with zero missing and zero duplicated. | Passed | `burst-ids`, `burst-counts.json`, `hooks.jsonl` |
| Worker outage and return | A Message written while the second Worker is down waits and reaches the original seat once after recovery | After the Worker process exited, the write returned `waiting` and the receiver count was zero. The Worker reconnected with the same Node ID and a new connection generation. The original Delivery ID then started and the receiver count was one. | Passed | `offline-before-count`, `offline-after-count`, `offline-ledger-route.jsonl` |

The driver waited on process exit, hook log changes, and terminal output
with fixed deadlines. Concurrent sends used one batch of sixteen.
The private-home run had no default macOS keychain available, and
`operator forget` in that environment could only confirm protected-file
cleanup. In the normal-home control, `operator forget` returned exit 0
with both removal statuses cleared, and `config explain` showed no selected
credential at the trial origin. Both disposable Servers and databases were
removed.

The tested revision predates the later changes to Claude Picker socket
recognition and same-origin Worker re-enrollment. The observations apply
to the exact build above.
