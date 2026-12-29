# v0.0.3 acceptance evidence reconciliation

## Earlier completed checks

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

## Remaining rows for v0.0.3

Track exact-build acceptance in one checklist per outcome.

| Outcome | Checklist |
| --- | --- |
| Installed delivery and seats | [Direct delivery](../../openspec/changes/deliver-directly/tasks.md), [seat recovery](../../openspec/changes/rebind-member-session/tasks.md), [cancellation](../../openspec/changes/deliver-task-cancellation/tasks.md), [shared configuration](../../openspec/changes/add-shared-config/tasks.md), [host boundary](../../openspec/changes/isolate-terminal-host-boundary/tasks.md) |
| Installed login, authority, repair, and removal | [Unix services](../../openspec/changes/autostart-services/tasks.md), [installation convergence](../../openspec/changes/converge-local-installations/tasks.md), [TLS enrollment](../../openspec/changes/use-code-enrollment-only/tasks.md), [Windows Worker](../../openspec/changes/support-native-windows-worker/tasks.md), [Windows coordinator](../../openspec/changes/use-enrolled-nodes-for-daily-operations/tasks.md) |
| Replacement, restore, and publication | [Stage 1 matrix](../../openspec/changes/recover-commands-during-server-replacement/design.md#stage-1-acceptance), [Server deployment](../../openspec/changes/define-central-server-deployment/tasks.md), [release criteria](../roadmap/v0-0-3.md#completion-criteria), [publication](../release.md#prepare-and-publish-later-releases) |

Same-build replacement still requires five HTTP and five HTTPS Server swaps,
plus the separate negative cases, on the release candidate. The old-to-new
cohort is in [next-release verification](../roadmap/v0-0-3.md#next-release-verification).
