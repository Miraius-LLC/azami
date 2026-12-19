# Tasks

## 1. Qualify the launch

- [ ] 1.1 Qualify the installed protocol versions in disposable panes.
  On Windows 11 x64 as a standard user and on macOS, start Codex on stdio
  and get the exact thread ID with zero prompts. On macOS do the same with
  Antigravity ACP v1 and its session ID. Verify launch-scoped tool
  registration for both providers and record the version and outcome.
- [ ] 1.2 Exercise user input, response display, normal approval, refusal,
  interruption and exit on all three combinations. Verify timeout, EOF, abrupt owner exit
  and exit during approval cancel pending input and leave no launch-owned
  children or live tool endpoint. Attempt a second conversation on the
  same launch and require exit and fresh seating to change conversations.

### Codex launch evidence

Codex CLI 0.179.0 returned a thread ID before the first prompt on macOS
through `azami --json agent run codex` and on Windows 11 x64 through a
direct App Server stdio probe as a standard user. Both used isolated
configuration and counted zero connections to the loopback model
endpoint. Two macOS launches returned distinct thread IDs and launch
generations. The macOS foreground client also closed its direct Codex
child after terminal EOF, `/exit`, and abrupt client termination before
the first prompt. A protocol fixture exercises approval, refusal, and
interruption for the current turn.

The Azami executable built and returned an ID before input on
Windows 11 x64 from an interactive standard-user logon at BelowNormal
priority. No model connection was accepted. A stalled provider fixture
and its child stopped after the Windows shutdown deadline and after
forced termination of the foreground client. On macOS, an App Server
`command/exec` probe started a local command and its child without a
model turn. Both processes stopped on `/exit` and on forced termination
of the foreground client. A separate provider fixture confirmed that
the supervisor stopped the process group while provider stdin was
blocked.

An isolated macOS Codex App Server discovered two invocation-only stdio
MCP fixture tools on the new thread before the first prompt. The fixture
has no Member authority. The Server accepts typed ownership evidence
from the authenticated Worker generation with the negotiated capability.
It keeps the evidence out of legacy seating and Delivery.

The Worker transport now carries typed evidence from its host's
observation subscription. It removes the whole owned session from the
wire report unless both peers negotiate ownership. A fixture publishes
ownership for one pane, leaves the adjacent pane's session alone, and
withdraws the owned session with the next ordered update.

On Linux, an isolated Herdr 0.9.5 pane launched Codex CLI 0.179.0 via
Azami against a loopback model endpoint and a disposable enrolled Server.
The launcher confirmed both MCP tools and the Worker accepted the real
adapter's connection before the first prompt. The Server observed the
owned pane and withdrew the observation on exit. This passed with a
foreground Worker and with the managed host and pinned delivery child.
The managed run started the host directly using a private service
definition. Both runs accepted zero model connections.

The isolated macOS foreground Worker also passed the pre-prompt
connection, observation and withdrawal check with zero model
connections. This trial did not load a managed LaunchAgent.

Windows terminal interaction and approval, turn-driven descendant
cleanup, Windows owned observation, and ACP remain to be qualified. A
full Task-to-Result cycle in a real provider pane remains to be qualified.

## 2. Integrate seating and authorization

- [ ] 2.1 Connect the verified owner to Worker observation and picker.
  Exclude the pane before the handshake and show its exact observation
  and revision after it is ready. Reject an adjacent pane, replacement,
  disconnect, late notification and the same provider ID in a fresh launch.
  On Windows reject live endpoints from another logon of the same account
  and from another user.
- [ ] 2.2 On Windows Codex, macOS Codex and macOS Antigravity, verify that
  the two tools register before input and expire with the launch. Verify
  no long-lived bearer and no connection reference in logs or history.
  Pin the authorized Server, Team, Member and placement. Test ambiguous
  same-pane placements, another Team's Task, another Member's Task, and
  reassignment between Prepare and Execute. Require assigned Tasks only
  and zero out-of-scope Result effects. Retain the normal boundary for
  general CLI commands. Select the Member with the picker and complete
  Task list, Result, coordinator read and close.
- [ ] 2.3 On all three combinations, pause a Task read after Prepare and
  before response release. Lose the launch and withhold the buffered
  result. Pause a Result after Prepare but before Execute, then lose
  the launch and require zero Result RPCs and no Ledger change. Run
  write-first and withdrawal-first at the shared final Server gate on
  both SQLite and PostgreSQL. Pause with the write transaction open
  before COMMIT for withdrawal-first and at COMMIT completion for
  write-first. Assert respectively rollback with zero Report body,
  Event and Command range, or one original effect and no subsequent
  admission. Lose the commit response, reconcile only by original
  Command ID, and verify no second effect. Cover replacement as well
  as withdrawal and exercise the same gate with qualified Claude
  attachment evidence in the Claude change.

### Codex seating evidence

On Linux and macOS, Herdr 0.9.5 ran a disposable Codex App Server
protocol fixture and the real Azami stdio MCP adapter. The pane had no
eligible picker revision while the fixture withheld its thread ID.
After verification, the actual Formation picker seated the owned pane.
With a separate coordinator seat, the fixture listed its assigned Task,
submitted a Result, and the coordinator read and closed it. Audit checks
found no launch reference in the temporary files or terminal history and
confirmed that the provider did not inherit the credential environment
sentinel. No model connection was accepted.

The fixture then returned the same native conversation ID on a fresh
launch in the same pane. The picker returned a different launch binding
and revision, and the fresh launch could not list Tasks under the
previous placement. On both systems, installed Codex CLI 0.179.0 also
registered the two tools and reached an eligible picker observation
before input, with zero connections to the loopback model endpoint.

Server checks cover an adjacent pane, an expired Worker generation, an
out-of-order observation, the coordinator role, ambiguous placements,
cross-Team and cross-Member requests, and reassignment after Prepare.
Windows Codex and Antigravity acceptance remain open.

## 3. Retire the stock Codex path and qualify the release

- [ ] 3.1 Verify that an old Worker paired with the new Server blocks
  activation while it can present legacy terminal observations. Retire
  its generation and prove it cannot reconnect into the enabled mode.
  Exercise new and old CLIs, old credential issuance and use of an issued
  credential, saved placements and explicit rebind or recovery, stale
  observations, late hooks, and a different launch with the same native
  ID. Require current owned evidence at picker, seating, placement
  recovery, Prepare, Execute, Delivery and Receipt. Qualify on all
  supported Codex platforms while preserving ordinary terminal work.
- [ ] 3.2 Verify Windows deferral before offer reservation. On a mixed Node
  exercise eligible Claude Code Task and Message traffic alongside manual
  and retired stock targets. For ineligible new attempts require zero
  permits, provider submissions and Receipts, including retry and recovery.
  Verify valid late evidence for an already admitted old attempt is recorded
  once on its original Ledger without reviving input or authority. Verify
  capacity release and eligible Delivery and Receipts. Qualify normal Worker
  replacement with owner continuity and no intervention. A separate
  lost-continuity test requires withdrawal and explicit reseating. It
  cannot pass the normal replacement release check.
- [ ] 3.3 Qualify the macOS upgrade with pre-upgrade notice and runtime
  status. State that the owned pane is Member-only, Tasks and
  notifications do not arrive automatically, and the user asks for
  Task list and Result in the owned pane. Use a separate supported
  coordinator seat for read and close. Confirm the release decision on
  automatic owned Delivery and document the chosen flow. Follow
  [the Windows tasks](../support-native-windows-worker/tasks.md#3-publish-the-manual-workflow-through-winget)
  for installed acceptance. Keep v0.0.3 gated on Windows Codex, macOS
  Codex and macOS Antigravity. Run workspace, OpenSpec and docs checks on
  the implementation candidate.
