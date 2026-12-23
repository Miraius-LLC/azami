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

On Windows 11 x64, a standard-user interactive logon ran Azami in an
isolated Herdr 0.9.5 pane with Codex CLI 0.179.0. Before the first prompt,
the real App Server returned a thread ID and registered the two tools.
The Worker verified the named-pipe and process chain and sent the typed
owned observation to a disposable protocol peer. It offered no automatic
Delivery, input or Receipt capabilities. The loopback model endpoint
accepted zero connections. Two live fixture pipes answered raw reads
and were refused by peer verification before an Azami request was sent:
one belonged to another logon of the same account, and one to a
different Windows account.

A separate native Windows run used a scripted App Server to exercise
terminal input, response display, approval, refusal, interruption, exit
during approval, terminal EOF, abrupt owner termination and startup
timeout. The approval was cancelled on orderly exit and EOF. The provider
and its descendant were gone after every case, including termination and
timeout. The scripted provider makes no network calls.

The Windows regression closes only the Worker lifetime pipe during
approval, while terminal input and provider stdio are still open. The
scripted provider receives a cancel reply for the pending request and
an interrupt for the active turn. The provider stays running afterward
so the test can verify that the shutdown deadline reaps its job and child.

On the first Windows workspace run, the existing
`unusable_matching_private_ca_is_not_treated_as_absent` test failed with
exit 12 and `missing_local_credential`. The final run passed the same test
with the expected exit 69. The cause is unconfirmed. If it recurs, use the
same fixture origin and interactive logon to record credential presence
immediately after the parent saves it
and during the child CLI lookup. Compare the failing assertion, child
diagnostic and exit status. Record presence only and keep credential
values out of the output.

ACP remains to be qualified. The Codex seating evidence below records
Task-to-Result verification with scripted App Servers.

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

On Windows 11 x64, native Herdr 0.9.5 ran the owned launcher in a
standard-user interactive logon with a disposable, name-verified HTTPS
Server. Before the scripted App Server supplied its thread ID, the
Windows pane and its neighbor had no eligible picker revision. A
separate Linux coordinator selected the Windows pane in the Formation
picker. The real stdio MCP adapter listed the assigned Task and
submitted its Result. The coordinator read the Report and closed the
Task. Ending the launch withdrew its picker revision. A new launch in
the same pane returned the same native thread ID with a different
binding and revision, and its tools could not use the previous placement.

The Windows fixture checked the provider environment and isolated
terminal history and files for bearer or launch-reference exposure.
Installed Codex CLI 0.179.0 also registered both tools and published an
eligible picker revision before the first prompt. Its exit withdrew the
revision. Both Windows paths recorded zero connections to the loopback
model endpoint.

Server checks cover an adjacent pane, an expired Worker generation, an
out-of-order observation, the coordinator role, ambiguous placements,
cross-Team and cross-Member requests, and reassignment after Prepare.
The Windows run passed the same SQLite authorization and seating
regressions, along with the Worker generation and named-pipe checks.
Antigravity acceptance remains open.

### Codex launch-loss evidence

On Linux and macOS, the disposable Herdr and Codex App Server fixture
withheld a successful Prepare reply during Task list and during Result.
Withdrawal before either reply reached the Worker prevented Execute.
A second Task list case held the successful read reply with the assigned
Task in it, replaced the launch in the same pane, and verified that the
provider received no reply from the expired launch. These checks made
zero Result Execute calls and left the SQLite Event, Report content and
Command range rows unchanged. The tool regression also checks that
foreground loss suppresses a buffered reply while the lifetime channel
stays open. The provider fixture made zero model calls.

On both SQLite and PostgreSQL, the Server regression also holds the
assembled Task list immediately before the final Node gate. It checks
that the assigned Task is in the buffered response, completes withdrawal
or replacement, and verifies that Execute returns a typed refusal with
no Task data. The Herdr fixture separately covers the case where the
Server has already sent its response.

The Server checks six Result cases on each backend. They test withdrawal
and replacement before the Node gate, after the
Report body, Event and Command range were staged. Both roll back all
three. It pauses successful writes at COMMIT completion while the Node
gate is held and verifies one original effect and rejection of later
admission. The Task's Result Event sequence identifies both the stored
body and the Command range. With a lost acknowledgement, the authorized coordinator
finds the existing Report by its original Command ID in Task history,
and the Ledger records no additional effect.

On Windows 11 x64, native Herdr in a standard-user interactive logon
ran the owned launcher, a scripted Codex App Server and the real stdio
MCP adapter. A proxy held successful replies from a disposable HTTPS
Server. Both withdrawal and same-pane replacement were tested at three
points. Holding Task list after Prepare prevented read Execute. Holding
its Execute reply, which contained the assigned Task, gave neither
launch a tool reply after release. Holding Result after Prepare
prevented Result Execute. In all six cases the Event, Report content
and Command range rows stayed identical, and no model connection
was made. The combined run stopped on a launch-verification refusal
before its last case. Result replacement passed in a fresh fixture.
A follow-up reproduced the same refusal with repeated launches in one
pane and no Team, seating or Task operations. Herdr 0.9.5 could return a
cached shell-only foreground list while the provider was already
running. Windows retries the entire initial check once after 250 ms if
all other ownership checks pass and the foreground list contains only
the verified pane shell. An empty list or a different foreground PID
without the expected provider is refused immediately. The initial
checks, publication and final ACK share a 500 ms deadline. A synchronous
check that returns a late success cannot publish or acknowledge the launch.

With the fix, the same Windows pane and Worker reached the eligible
picker observation on all 20 scripted App Server launches and all six
installed Codex CLI 0.179.0 launches under Herdr 0.9.5, before any
prompt. Each launcher exited and its picker observation was withdrawn
before the next launch. There were zero ownership refusals, model
connections or Formation command requests.

After restricting the retry to a shell-only response and enforcing the
absolute deadline, the same fixture completed 20 more scripted App
Server launches with zero ownership refusals, model connections or
Formation command requests.

Windows also passed the four MCP foreground-loss regressions and the
same Server Node gate contract on SQLite and on a disposable PostgreSQL
database reached over a loopback test tunnel. Antigravity qualification
and the Claude attachment cases remain open in their respective work.

## 3. Retire the stock Codex path and qualify the release

Land and enable stock rejection last, after both stages of
[owned Codex Delivery](../deliver-tasks-to-owned-codex/tasks.md) and the
coordinator migration have passed. Apply only the approved role scope.
Typed ownership checks and late-Receipt tests can land earlier.

- [ ] 3.1 Verify that an old Worker paired with the new Server blocks
  activation while it can present legacy terminal observations. Retire
  its generation and prove it cannot reconnect into the enabled mode.
  Exercise new and old CLIs, old credential issuance and use of an issued
  credential, saved placements and explicit rebind or recovery, stale
  observations, late hooks, and a different launch with the same native
  ID. Within the approved retirement scope, require current owned
  evidence at picker, seating, placement recovery, Prepare, Execute,
  and new Delivery admission. Verify Receipt reconciliation under 3.2.
  If stock coordinators are retained, use the same candidate to prove
  vacancy-to-coordinator selection, seating and recovery, credential
  issuance and use, Prepare and Execute, and eligible notifications
  and Receipts for the verified coordinator. Exercise Team creation,
  Task creation, Messages, cancellation, Result read and close. Prove
  an ordinary stock Member cannot use the same entry points, including
  with a stale coordinator binding or a requested role that disagrees
  with the current placement. Qualify on all
  supported Codex platforms while preserving ordinary terminal work.
- [ ] 3.2 Verify Windows deferral before offer reservation. On a mixed Node
  exercise eligible Claude Code Task and Message traffic alongside manual
  and retired stock targets. For ineligible new attempts require zero
  permits, provider submissions and Receipts, including retry and recovery.
  Verify valid late evidence for an already admitted old attempt is recorded
  once on its original Ledger without reviving input or authority. Verify
  capacity release and eligible Delivery and Receipts. Qualify normal Worker
  replacement with owner continuity and no intervention, including a Task
  Delivery in flight. This is the shared Worker acceptance for both
  changes. A separate
  lost-continuity test keeps the conversation local and authority withdrawn.
  Any move outside verified same-window continuation requires authorized
  seating. This case cannot pass the normal replacement release check.
- [ ] 3.3 Qualify the macOS upgrade with pre-upgrade notice and runtime
  status. State that the owned pane is Member-only. Explain automatic
  Task Delivery on qualified Codex panes and the manual Task list and
  Result flow for manual panes. Use a separate supported coordinator
  seat for read and close. Follow
  [the Windows tasks](../support-native-windows-worker/tasks.md#3-publish-the-manual-workflow-through-winget)
  for installed acceptance. Keep v0.0.3 gated on Windows Codex, macOS
  Codex and macOS Antigravity. Run workspace, OpenSpec and docs checks on
  the implementation candidate.

### Stock Codex cutover evidence

The Server tests exercise the Worker handshake before and after fencing
an incompatible generation. They retain heartbeat-only access for a
Worker that explicitly negotiates that scope. The SQLite and PostgreSQL
cases reject stock Codex discovery, credentials, seating, and new
Delivery authority. A coordinator can explicitly recover the saved
placement to a verified owned launch. The old Ledger still accepts
matching late hook evidence for an admitted Delivery once, and rejects
it for a Delivery without admission.

An isolated Herdr session on Linux and macOS still accepted ordinary
terminal input in the stock pane after the picker excluded it from seating. The
candidate CLI refused work from that pane on both platforms. The
previous CLI was also refused on Linux. A scripted App Server reused its
native conversation ID and received a distinct verified launch and
picker revision. The fixtures made zero model calls.

Windows passed the Server cutover and owned launcher and MCP
regressions in a standard user's interactive logon. A native Windows
Herdr cutover with the previous and candidate CLIs remains to be run.

The workspace run passed 1,335 standard tests. On the PostgreSQL retry,
74 of 76 passed. The two CLI coordinator suites reported unknown
outcomes during writes whose COMMIT exceeded one second. The owned
cutover regressions passed on both backends.
