# v0.0.3 acceptance evidence reconciliation

## Earlier completed checks

The original inventory at
`796843540:docs/reviews/v0-0-3-acceptance-evidence.md`
preserves the evidence and disposition of each original row.

| Goal | Closed rows | Evidence |
| --- | ---: | --- |
| Command authority and reconciliation | 12 | [Server client](../../openspec/changes/archive/2026-12-29-add-server-client/tasks.md), [Team Messages](../../openspec/changes/archive/2026-12-29-add-team-messages/tasks.md), [seated commands](../../openspec/changes/archive/2026-12-29-seated-run-commands/tasks.md), [enrolled Node operations](../../openspec/changes/use-enrolled-nodes-for-daily-operations/tasks.md) |
| Seats, delivery, and notices | 14 | [Direct delivery](../../openspec/changes/deliver-directly/tasks.md), [cancellation fixture](../experiments/worker/cancellation-notice-pty.md), [host boundary](../../openspec/changes/isolate-terminal-host-boundary/tasks.md), [seat recovery](../../openspec/changes/rebind-member-session/tasks.md), [notice controls](../../openspec/changes/archive/2026-12-29-notify-member-turn-ended/tasks.md), [shared configuration](../../openspec/changes/archive/2026-12-30-add-shared-config/tasks.md) |
| Installation, deployment, and recovery | 13 | [Installation convergence](../../openspec/changes/converge-local-installations/tasks.md), [deployment checks](../../openspec/changes/define-central-server-deployment/tasks.md), [readiness probe](../../openspec/changes/archive/2026-12-29-explain-ledger-reader-shutdown/tasks.md), [Linux installation and replacement](../experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal), [restore and Receipt controls](../experiments/server/operational-replacement-acceptance.md#linux-follow-up) |

The Windows full checks passed on `e6013402c` (1,249 tests) and
`98d47154b` (1,303 tests). After an earlier same-subscription Report wait
failure, all 20 focused reruns passed. The original failed run remains in the
inventory. The `e6013402c` run also passed 2,064 macOS tests, 1,997 Linux
tests, 141 PostgreSQL 19 tests, and 56 substitute scenarios. Fourteen of
15 real-agent trials passed. The Herdr Team creation timeout passed in a
separate run on the same build.

The same-terminal Claude Code repair (`53ff7ee00`, exercised on
`ea94ecfff`) delivered the Member's pending Message and the coordinator's
pending Result once each. The coordinator could also read the earlier Report.
The `member/show` substitute scenarios passed all four ordinary-terminal and
all four Herdr pairings on `cac707c2e`. Earlier real Herdr resumes retained
the seat, pending work, and Report authority.

The [Linux replacement record](../experiments/server/operational-replacement-acceptance.md#linux-follow-up)
covers one HTTP Server swap and one HTTP Worker child swap, plus separate-Node
TLS evidence. Earlier subsets include
[one same-build HTTP and three same-build HTTPS swaps](../experiments/server/develop-server-swap-stage-one.md#ordered-drain-results).
Use `daa80da09:docs/reviews/v0-0-3-acceptance-evidence.md` for the earlier
row-by-row inventory and its partial results.

## Candidate workspace checks

For `42f88431e`, 2,484 macOS, 263 PostgreSQL 19, and 2,419 Linux arm64 tests
passed on that exact revision. The Windows suite has not run there; Clippy for
both Windows targets passed. The full Linux x86-64 suite was not repeated.

For `09326dc79`, 2,398 macOS, 2,333 Linux arm64, and 1,455 Windows tests passed
on that exact revision. Of 242 PostgreSQL 19 tests, 241 passed there. The
remaining query-count test expected a history read that the Server can already
have finished. `eb0ab211e` corrects that count and passed 60 concurrent repeats,
including two with the earlier read. It changes that test only. The full Linux
x86-64 suite was not repeated.

For `adccc0f42`, 2,395 macOS, 237 PostgreSQL 19, 2,329 Linux arm64, and 1,445
Windows tests passed on that exact revision, with an ordinary Antigravity CLI
window open during the macOS run. The full Linux x86-64 suite was not repeated.

For `a459b6d30`, 2,390 macOS and 237 PostgreSQL 19 tests passed on
`8464c99fc`, as did 1,444 Windows tests and native checks of Herdr
removal, the seated CLI, and ConPTY.
After a Linux-only build repair, 2,323 tests passed on both Linux arm64 and
x86-64 at `c9627e2ae`. The remaining commits changed documentation only.

For `a800f815d`, 2,394 macOS, 237 PostgreSQL 19, 2,328 Linux arm64, and 1,445
Windows tests passed on that exact revision. The full Linux x86-64 suite was
not repeated.

For `e894ff678`, 1,445 Windows tests passed. The preceding test-only revisions
passed 2,392 macOS and 237 PostgreSQL 19 tests at `a521acaae`, and 2,325 Linux
arm64 tests at `55d6bf2ee`. The full Linux x86-64 suite was not repeated for
this build. Installed-platform and publication checks are tracked below.

## Everyday rollout

On December 31, `a459b6d30` replaced the everyday Server and the Workers on
macOS, Linux, and Windows. The Server was ready again after 793 ms and all
66 seats were unchanged. In the following nine hours, 616 Messages and 117
Reports left no delivery waiting for a Worker, none with unknown input, and
no false closure notice. The two macOS Workers disconnected only during the
replacement. No write was observed during the outage, so this does not count
as a passing cycle in the
[replacement trial](../experiments/server/operational-replacement-acceptance.md#passing-a-cycle).

On January 1, that build lost the observation of one macOS Claude window
for about 11 minutes while another Claude window on the machine kept working.
The seat could not send Messages or Tasks until the Worker restarted. A
regression test reproduces a matching interruption, although the incident logs
cannot prove the same order. `e894ff678` then replaced the Server and Workers
on all three systems. The Server was ready after 2.1 seconds and all 66 seats
were unchanged. Later that day, `a800f815d` shipped the repair to the Server and
all four machines. The Server was ready after 1.5 seconds, the seats were
unchanged, and a Message round trip between two seated windows passed.
`adccc0f42` then shipped verified callers for shared Antigravity windows to the
same five places. The Server was ready after 1.6 seconds, all 54 seats were
unchanged, and the Message round trip passed. `09326dc79` followed on the same
day. The Server was ready after 1.5 seconds and all 75 seats were unchanged.
The timed Message probe did not finish because its two windows each waited in a
foreground command. Both probe Messages started once those commands ended, and
an ordinary round trip passed after the Workers were replaced.

On January 2, every machine in the everyday environment was restarted for
planned maintenance with `09326dc79` installed: the hosts of the Server,
PostgreSQL, the Linux Worker, and the Windows Worker several times, and both
Macs once. The Server returned on the same build each time, all 75 seats and
every pending delivery were unchanged afterward, and the Ledger kept every
Event up to the last check before each stop. Restarting only PostgreSQL also
recovered without a Server restart.

Two steps still needed a person. On one Mac, 2 of 24 reopened agent windows
did not return to their seats and were moved by command. On the other, all 15
windows returned by themselves, but the Worker had exited under load during
startup and stayed stopped until it was restarted by command. Repairs for both
are queued for the next build. Agent windows on the Linux machine closed with
it, so their return through a reopened conversation is not part of this
result.

`42f88431e` replaced the Server and all four Workers later that day. The
Server was ready 1.3 seconds after the stop was requested, all 75 seats were
unchanged, no Message or Task was newly waiting or uncertain, and a Message
round trip between two seated windows passed after the new Server was
ready. The full Windows suite for this build has not run yet.

## Installed Task cancellation

On January 1, `adccc0f42` handled three cancellations in one ordinary Claude Code
window on macOS. During a 45-second command, the conversation received one
notice after the command finished, and the replacement Task followed. The
command was not stopped. After `/clear`, the seat and its open Task moved to the
successor conversation, which received one notice. After the agent exited and an
unrelated conversation started in the same window, the notice stayed pending
and no input reached the new conversation during a 20-second observation.
Cancellation does not stop a running tool, and a notice for an ended
conversation can remain pending.

## Antigravity in everyday windows

On January 1, two ordinary Antigravity CLI 1.6.7 windows on macOS took seats
through the CLI. Each received a Task automatically and returned its Report
from its own seat. A Message round trip also passed. A second Mac then exchanged
Tasks and Reports with real windows. Picker seating on an everyday build and
the real CLI on Linux remain open.

## Focused recovery checks

- `5d3d207ae` and `15906e6f3` cover [window observation timeouts](../../openspec/changes/archive/2026-12-31-wait-for-confirmed-window-loss/tasks.md).
  `quiet_snapshot_timeouts_keep_verified_conversations_on_the_same_subscription`
  verifies that a partial inventory does not establish window loss.
- `8b99ab719` checks first-input refusal on unverified windows in
  `sqlite_unverified_window_does_not_reserve_first_input` and its PostgreSQL
  counterpart. `d0f13628d` covers a late Codex reply in
  `late_read_reply_does_not_cancel_codex_close_readiness`. The same-fixture
  [resume timing comparison](../experiments/worker/codex-thread-close-observation.md#quiet-comparison-on-december-31-2026)
  recorded one input to the original conversation on each development build.
- The [initial observation recovery change](../../openspec/changes/archive/2026-12-31-recover-initial-observation-waits/tasks.md)
  covers both databases, including the passing PostgreSQL 19 rerun of the
  600-second soak after the cancellation reservation race was fixed.
- The [Message reconnect checks](../../openspec/changes/archive/2026-12-31-separate-message-reconnect-checks/tasks.md)
  cover fresh input order and a late Receipt while an earlier Message is
  still being checked.
- `ce6230b71` covers
  [coordinator moves across Nodes](../../openspec/changes/archive/2026-12-31-preserve-tasks-across-node-moves/tasks.md).
  SQLite and PostgreSQL verify that the new Node finds the pending Task
  and that the original Command ID still resolves the committed move.

## Remaining rows for v0.0.3

Track exact-build acceptance in one checklist per outcome.

| Outcome | Checklist |
| --- | --- |
| Installed delivery and seats | [Direct delivery](../../openspec/changes/deliver-directly/tasks.md), [seat recovery](../../openspec/changes/rebind-member-session/tasks.md), [host boundary](../../openspec/changes/isolate-terminal-host-boundary/tasks.md), [Antigravity](../../openspec/changes/deliver-antigravity-notices/tasks.md#3-deliver-and-recover) |
| Installed login, authority, repair, and removal | [Unix services](../../openspec/changes/autostart-services/tasks.md), [installation convergence](../../openspec/changes/converge-local-installations/tasks.md), [Windows Worker](../../openspec/changes/support-native-windows-worker/tasks.md), [Windows coordinator](../../openspec/changes/use-enrolled-nodes-for-daily-operations/tasks.md) |
| Replacement, restore, and publication | [Stage 1 matrix](#same-build-server-replacement), [Server deployment](../../openspec/changes/define-central-server-deployment/tasks.md), [release criteria](../roadmap/v0-0-3.md#completion-criteria), [publication](../release.md#publication-checks) |

### Same-build Server replacement

This qualification remains open. On the release candidate, use disposable
PostgreSQL 19 with SCRAM. Complete at least five same-build Server swaps
over loopback HTTPS and five over remote HTTPS with active Workers and Teams.
Verify the certificate and name in both. Worker enrollment requires HTTPS
even on loopback, so a plain HTTP cohort cannot have an active Worker.
Exercise create, write, read, wait, list and show, including callers with
several seats, the local Server administration commands that replaced
Operator mode, and hook intake. Require zero failed commands, missing
or duplicate effects, or manual recovery in the routine cohorts.

These swaps keep one build in place. The
[operational cycles](../experiments/server/operational-replacement-acceptance.md#passing-a-cycle)
replace one build with the next and are counted separately.

Cover lost read replies and continued pages, lost write replies after
COMMIT, pending Results, and interruption between preparation and execution.
Check that original command and Receipt identities survive. Record stages
and keep failed runs. Run long outages, genuine authority refusal, and
unknown write outcomes as separate negative cases. Use the approved
fallback policy and run strict OpenSpec and workspace checks on the same
candidate. The [trial design](../../openspec/changes/archive/2026-12-30-recover-commands-during-server-replacement/design.md#stage-1-acceptance)
links to the earlier experiments. The old-to-new cohort remains in
[next-release verification](../roadmap/v0-0-3.md#next-release-verification).
