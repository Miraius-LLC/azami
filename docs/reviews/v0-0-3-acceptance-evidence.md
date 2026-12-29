# v0.0.3 acceptance evidence reconciliation

## Completed checks

The original inventory at
`796843540:docs/reviews/v0-0-3-acceptance-evidence.md`
preserves the evidence and disposition of each original row.

| Goal | Closed rows | Evidence |
| --- | ---: | --- |
| Command authority and reconciliation | 12 | [Server client](../../openspec/changes/archive/2026-12-29-add-server-client/tasks.md), [Team Messages](../../openspec/changes/archive/2026-12-29-add-team-messages/tasks.md), [seated commands](../../openspec/changes/archive/2026-12-29-seated-run-commands/tasks.md), [enrolled Node operations](../../openspec/changes/use-enrolled-nodes-for-daily-operations/tasks.md) |
| Seats, delivery, and notices | 14 | [Direct delivery](../../openspec/changes/deliver-directly/tasks.md), [cancellation fixture](../experiments/worker/cancellation-notice-pty.md), [host boundary](../../openspec/changes/isolate-terminal-host-boundary/tasks.md), [seat recovery](../../openspec/changes/rebind-member-session/tasks.md), [notice controls](../../openspec/changes/archive/2026-12-29-notify-member-turn-ended/tasks.md), [shared configuration](../../openspec/changes/add-shared-config/tasks.md) |
| Installation, deployment, and recovery | 13 | [Installation convergence](../../openspec/changes/converge-local-installations/tasks.md), [deployment checks](../../openspec/changes/define-central-server-deployment/tasks.md), [readiness probe](../../openspec/changes/archive/2026-12-29-explain-ledger-reader-shutdown/tasks.md), [Linux installation and replacement](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal), [restore and Receipt controls](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) |

The Windows full checks passed on `e6013402c` (1,249 tests) and
`98d47154b` (1,303 tests). After an earlier same-subscription Report wait
failure, all 20 focused reruns passed. The original failed run remains in the
inventory. The `e6013402c` run also passed 2,064 macOS tests, 1,997 Linux
tests, 141 PostgreSQL 19 tests, and 56 substitute scenarios. Fourteen of
15 real-agent trials passed. The Herdr Team creation timeout passed in a
separate run on the same build.

## Remaining rows for v0.0.3

The release candidate has 36 open rows: four candidate checks, 15 Mac
installed checks, 14 Windows GUI checks, and three publication checks.
The existing rows retain their original inventory identifiers and
dispositions. The Windows coordinator workflow is an added requirement
from 2026-12-28. Exact-build platform verification still follows the
[release criteria](../roadmap/v0-0-3.md#completion-criteria).

| Original task row or workflow | Disposition | Evidence or remaining check |
| --- | --- | --- |
| `add-shared-config:5` | Mac installed run | Match one failure notice to the original pending Message and confirm zero recipient input in the installed Herdr run. |
| `autostart-services:5` | Mac installed run | Reboot a clean Mac installation and verify the new Worker PID and the same Node. |
| `autostart-services:9` | Candidate checks | The [Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) recorded relogin on the same Nodes, late Task delivery once with a start Receipt, uninstall, and cleanup. Service restart and journal-failure handling remain open under [Linux service acceptance](../../openspec/changes/autostart-services/tasks.md#2-linux-worker). |
| `converge-local-installations:11` | Mac installed run | Check one parent, child, and listener on fresh installation and bootstrap, including the incompatible-child refusal and Linux control. |
| `converge-local-installations:14` | Mac installed run | Verify installed child replacement preserves the listener and delivers the waiting Receipt once without repeating input. |
| `converge-local-installations:23` | Mac installed run | Verify repair and upgrade preserve enrollment and foreign settings. Share the Windows installation and removal result. |
| `converge-local-installations:18` | Mac installed run | Qualify the installed Unix provider round trips and share the Linux and Windows manual workflow evidence. |
| `define-central-server-deployment:5` | Candidate checks | The [earlier Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) covered effective ports, shutdown, request recovery, and zero Ready results with an unavailable Ledger. Repeat the deployment checks with the release image and the directly installed non-root service. |
| `define-central-server-deployment:16` | Candidate checks | The [earlier Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) reconciled original Messages, Tasks, and Results on both deployments. Verify replacement reads and writes on both documented deployments with the release build. |
| `define-central-server-deployment:11` | Publication | Check that the public image tag resolves to the approved digest and can be pulled anonymously. |
| `deliver-directly:4` | Mac installed run | The fixtures `a_pending_queue_acceptance_report_does_not_block_the_same_window` and `a_current_result_ends_the_assignee_task_waiting_display` cover continued delivery without repeated input and clearing the waiting display without a new Receipt. The [installed delivery check](../roadmap/v0-0-3.md#remaining-release-work) remains open. |
| `deliver-task-cancellation:10` | Mac installed run | Cancel in the installed CLI and verify one notice and Receipt in the original conversation and zero input in the reused window. |
| `isolate-terminal-host-boundary:5` | Windows GUI run | Complete two-logon Windows caller-proof negatives and the supported manual positive. Reuse the Unix control. |
| `isolate-terminal-host-boundary:13` | Mac installed run | Lose a Picker confirmation reply and reconcile from the display with the original ID and no input in another seat. |
| `isolate-terminal-host-boundary:14` | Mac installed run | Unregister during observation without changing foreign integration. Verify independent input and zero disabled-plugin input, including the Windows control. |
| `isolate-terminal-host-boundary:18` | Mac installed run | C08: the 25th build adds both-Ledger delivery and Receipt contrasts. Verify the neutral window selector and shipped core skill with the installed candidate and share the Windows result. |
| `isolate-terminal-host-boundary:19` | Mac installed run | Run the installed hook without the plugin, then compare the same candidate's bundled and standalone assets. Share the Windows result. |
| `rebind-member-session:15` | Mac installed run | Switch a real Claude conversation during input. Require zero remaining bytes in the new conversation and a late Receipt attached only to the old attempt. |
| `rebind-member-session:16` | Mac installed run | Earlier real Herdr resumes retained the seat, pending Message and Task, and Report authority. The same-terminal repair (`53ff7ee00`, exercised on development build `ea94ecfff`) passed the real Claude Code Member and coordinator controls. The Member received the pending Message once. The coordinator received the pending Result once and could read the earlier Report. `member/show` passed all four ordinary-terminal and all four Herdr substitute pairings on `cac707c2e`. Repeat the installed workflow and old-seat checks on the exact candidate. |
| `recover-commands-during-server-replacement:12` | Candidate checks | The [Linux follow-up](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) records one loopback HTTP Server swap and one HTTP Worker child swap, plus earlier separate-Node TLS evidence. Earlier passing subsets include three [old-to-new HTTP swaps](../experiments/server/develop-server-swap-stage-one.md#revised-candidate-results) and one HTTP and three HTTPS [same-build swaps](../experiments/server/develop-server-swap-stage-one.md#ordered-drain-results). The [Stage 1 matrix](../../openspec/changes/recover-commands-during-server-replacement/design.md#stage-1-acceptance) still requires five same-build Server swaps per transport and the separate negative cases. No qualifying same-build matrix runs on the release candidate are recorded here. The approved old-to-new cohort moved to [next-release verification](../roadmap/v0-0-3.md#next-release-verification) because v0.0.3 starts with a fresh Ledger and matching builds. |
| `recover-commands-during-server-replacement:24` | Windows GUI run | Keep the Windows Member, Status, Report and original subscription across replacement. Share both Ledger restores and verify old-authority refusal. |
| `support-native-windows-worker:5` | Windows GUI run | Approve enrollment from a standard Windows login and check the same Node after signing in again. |
| `support-native-windows-worker:9` | Windows GUI run | Use real Codex in the dedicated Herdr window and verify the pre-prompt thread and correct window authority. |
| `support-native-windows-worker:14` | Windows GUI run | Verify input refusal from another user or logon, a neighboring window, and an old generation. |
| `support-native-windows-worker:21` | Windows GUI run | Manually pick up one Task, report one Result, and close it from the coordinator, with zero automatic permits or start Receipts. |
| `support-native-windows-worker:28` | Windows GUI run | Use the approved CI ZIP with its provenance, digest, and signing decision for fresh installation, upgrade, and real Codex. |
| `support-native-windows-worker:39` | Windows GUI run | Install, reboot, complete the manual workflow, and remove the same candidate. Match the artifact identities across OSes. |
| `support-native-windows-worker:51` | Windows GUI run | Keep one console-free login Worker and owned scheduled entry through setup and sign-in. Remove only the owned registration. |
| `support-native-windows-worker:34` | Publication | Check the published tag against the approved digest and provenance. |
| `support-native-windows-worker:47` | Publication | Verify the package through the published channel after listing. |
| `use-code-enrollment-only:7` | Windows GUI run | Check Windows credentials in a standard interactive login before and after interrupted enrollment. |
| `use-code-enrollment-only:11` | Mac installed run | Verify the same Node, new Worker generation, old-generation refusal, and original Receipt after the Mac login or reboot. |
| `use-code-enrollment-only:15` | Windows GUI run | Linux accepted the trusted name and rejected both an untrusted CA and a name absent from the certificate with zero registrations. Complete the Mac and Windows login controls. |
| `use-enrolled-nodes-for-daily-operations:6` | Windows GUI run | The [Linux rehearsal](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) covered enrollment and cleanup. The [Linux follow-up](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) verified the other-user and revoked-credential refusals with zero writes or input. Complete the Windows same-logon control. |
| `use-enrolled-nodes-for-daily-operations:10` | Windows GUI run | Create a Team from an eligible unlabeled Herdr window and check refusal for foreign, occupied, and Member-only cases. |
| Windows coordinator workflow | Windows GUI run | In a standard Windows login on the installed candidate, run the workflow with Codex and Claude Code as coordinator, in turn. Create the first Team from the Windows window, seat a Member, send a Task, and verify the Report and a Message automatically appear in the Windows coordinator's conversation. Restart the Worker and verify the same Team and seat continue to send and receive work. |

The 31 deferred rows remain in [next-release verification](../roadmap/v0-0-3.md#next-release-verification).
