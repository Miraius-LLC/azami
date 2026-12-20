# Design

## Context

See proposal.md for the user need. Read-only inspection confirms the research:

| Existing boundary | Evidence in this checkout | Consequence |
| --- | --- | --- |
| Status reads replay and ordered Events | `packages/application/src/run_reads.rs:136-240` | Derive ownership, cancellation and report metadata without another store. |
| CLI maps existing status fields | `apps/cli/src/formation.rs:503-565` | Preserve fields and add a single overview object. |
| Report visibility is assignee/coordinator/Operator | `packages/application/src/authorization.rs:107-157` | Filter at the server, not in rendering. |
| Seat has Node, pane and session | `domain/formation/src/run/seating.rs:25,239` | Join by identity, never window name. |
| Registry exposes activity and continuity | `apps/server/src/workers/registry.rs:438-469` | No new provider read is needed. |
| Projection has no age timestamp | `apps/server/src/observations.rs:111-154` | Add volatile receipt timing, not a ledger Event. |
| Status handler currently only uses lifecycle | `apps/server/src/formation_reads.rs:85-125` | Compose authorized ledger rows with registry observations here. |
| Wait supports Progress and per-Task cursors | `apps/cli/src/task_wait.rs:11-65` | Keep wait for arrivals; status discovers owners and inspection targets. |

These are code facts, not runtime measurements. The cancellation incident is
reported by the coordinator; the examples below are proposed fixtures, not a
reproduction. `group-help-by-purpose` is absent from this checkout. Use existing
Run, Member, Task, Report, pane and observation terms; coordinate help wording
when that proposal becomes available. Keep this under the existing Run command
in ADR 0009, with no extra command or help category.

## Goals / Non-Goals

**Goals:** A single authorized snapshot that names the owner, work and window,
with enough provenance to choose a follow-up. Keep ordinary status usable with
an older 0.0.3-dev server and existing databases.

**Non-Goals:** Detecting stalled agents, reading window text, identifying a
question's meaning, auto-pinging, watch mode, cross-Run aggregation, report
bodies, a notification queue, Worker changes or a new durable projection.

## Decisions

### Extend status rather than add another read command

`azami run status --run run:example --as-member coordinator` adds a Member
section after its existing summary. JSON adds `result.member_overview` only;
existing fields and meanings stay intact. No extra required flag. This is a
current-state summary, not a report-history listing. The overview does not
replace `task wait --progress --after` for awaiting reported events.

### Derive bounded summaries from the same ledger snapshot

Build one logical row per currently seated Member, including Members with no open
Tasks, in Formation Role order (Member ID breaks ties). Do not manufacture rows
for empty Roles or former Members. Use the existing `ledger_sequence` as the
ledger snapshot boundary. Each row contains:

- `member_id`, `role_id`, `seat` (Node and pane IDs; no bearer/session secret).
- `open_tasks`: all currently owned, nonclosed Tasks, sorted by creation
  sequence; each has `task_id`, `has_result` and latest report metadata or null.
  Result does not close a Task. Canceled Tasks never appear here.
- `latest_report`: newest authorized report **authored by this Member**,
  across open, closed and canceled Tasks, or null. Include Task ID, current
  Task state (`open`, `closed`, `canceled`), report ID, kind, author, sequence
  and Event time. Use ledger sequence for ordering, not wall-clock time.
- `latest_cancellation`: newest canceled Task currently assigned to this
  Member, with Task ID, cancellation sequence/time, or null. Do not include
  cancellation prose. This remains visible when a Member has no open Tasks.
- `observation` and `next_commands` as below.

Handover moves open work to the current owner but does not rewrite report
authorship. Per-Task latest report may name a previous owner; the row's
`latest_report` must not falsely attribute it to the successor. A former
Member's history remains available through existing authorized report reads.
Do not silently truncate Task arrays. At 80 and 120 columns, use a labeled
Member block when the fields cannot fit on one physical row; put each open
Task on its own line. Preserve complete IDs and long Role names, moving a
value to its own line before soft-wrapping an over-width value. Never replace
IDs with shortened aliases or ellipses. Measure terminal display cells; use
80 columns when width is unavailable. JSON always contains all visible open
IDs. Common warnings and report-command templates appear once after the
entries; JSON retains concrete per-row next_commands. No titles,
report bodies or transcripts are fetched for this read.

### Respect existing authority

| Caller | New overview scope |
| --- | --- |
| Owning Operator, active coordinator | All currently seated Members of this Run |
| Ordinary current Member | Own row only; reports only for Tasks currently readable under `ReadReports` |
| Ended Run, owning Operator | Final seated rows and historical work metadata; live observation unavailable (`run_ended`) |
| Ended coordinator using late-receipt exception | Existing receipt output only; overview unavailable (`scope_restricted`) |
| Other/invalid caller | Existing authorization failure, no overview |

Apply scope before registry access or serialization. Preserve existing counts
and receipt visibility; a one-row view does not imply the Run has one Member.
Set `scope` to `run`, `self` or `none`. The text overview must explicitly say
“Below: your own details only (summary scope is unchanged)” for `self`, localized as
“以下は自分の分だけ（集計の公開範囲は従来どおり）”. Do not broaden the Member pane inventory
API or expose other Runs. Never fall back to Operator credentials. Reuse the
normal status authorization snapshot; do not add a second credential path.

### Observation is evidence, not work state

Join seat to Node + pane + session internally. A replaced session produces
`unavailable/session_mismatch`, not another agent's activity. Output Node/pane
IDs and optional current matched label as a window locator; escape terminal
control characters. No raw session ID or binding revision is needed publicly.

`observation` has `availability` (`available`, `unavailable`), `continuity`
(`current`, `stale`, `unknown`), nullable `activity`, nullable
`received_at` (UTC), nullable `age_ms`, and nullable `reason`. Reasons include
`not_observed`, `session_mismatch`, `run_ended`. Missing activity is displayed
as `unknown`; unknown provider strings remain literal observations, never
converted into a Task state. No observation differs from an observed pane
whose activity is unknown. Disconnected/gapped evidence is explicitly stale.

Record server receipt time and monotonic age in the volatile projection for
each accepted pane snapshot/update. Duplicate/out-of-order reports, heartbeats
and updates for other panes do not refresh it. A new snapshot can refresh
receipt age even if values are unchanged; this is **receipt age**, not provider
sample age or duration in that activity. Restart yields unavailable until a
new observation. If timing cannot be established, both fields are null and
age is `unknown`. No clock-based TTL is introduced: display age alongside
continuity even when current, e.g. `idle; current; received 12m ago`.

Ledger and observation snapshots are independent. Never imply atomic Task and
activity evidence, never label idle/blocked/silence as stopped, and never label
working as Task progress. There is no stalled flag, alert severity or duration
threshold. The screen footer states these limits; JSON has no inferred verdict.

### Inspection targets and cancellation example

`next_commands` contains shell-quoted, explicit-Run commands using the caller's
existing actor: `azami task reports TASK --run RUN --as-member CALLER` for
unique readable Task IDs named in the row for Member-mode callers. The current
CLI requires MemberArgs for reports (`apps/cli/src/formation.rs:941-950`),
so do not fabricate an Operator-mode report command. Operator rows instead
identify the Task and window and suggest `azami pane list`; report inspection
requires an explicitly selected authorized Member seat. Member-mode callers
get `azami member current` for checking their own seat, not the current
Operator-only CLI pane-list path. The status row itself locates the other
window for coordinators. This change does not extend either command's authority.
Preserve any explicit origin selection. Do not put credentials in commands. Show Node/pane IDs on every
row and ask the coordinator to inspect that window if reports do not explain
it; do not invent a window-focus command. Reports are paginated; follow their
existing continuation token to read more.

Cancellation acceptance fixture: Members 2 and 3 have canceled Tasks and no
open Tasks. Member 2 previously submitted Progress asking a question; Member 3
only has a question in the window. Their idle/blocked observations are current
and matched. Both rows retain canceled Task IDs and window locators; Member 2
also shows Progress on a canceled Task and a reports command. Member 3 has no
report and must be inspected in the named window. The screen makes both worth
checking without asserting they are waiting or claiming it saw their questions.
If newer reports/cancellations supersede those bounded summaries, or the
provider supplies no useful activity, the snapshot cannot guarantee discovery
of the old question. This limit is deliberate; no hidden history scan is added.

### Additive compatibility

Advertise optional capability `formation.run-member-status` in the existing
handshake (ADR 0003); do not make it a prerequisite for baseline status. Add
an optional overview message at a new unused field number in
`ReadRunStatusResponse`. Freeze all existing wire names, numbers and JSON
fields. No request or Worker protocol change. Regenerate committed bindings.

JSON overview shape is `{availability, reason, scope, members}`. Supported
active reads use `available`, null reason and the authorized scope. Older
servers without the capability produce `unavailable/unsupported/none` with
an empty array, not a claim that no Members exist. Ended restricted reads use
`unavailable/scope_restricted/none`. Supported empty Runs use
`available/null/run` and an empty array. If a server advertises support but
omits the overview, return the existing typed protocol-incompatibility failure
rather than inventing an empty success. Old clients ignore additive fields.

Old 0.0.3-dev server/new CLI must still return all baseline status fields and
an unavailable note. New server/old CLI retains baseline behavior. Existing
Worker observations are sufficient in both cases; no Event format, table,
reader-lease activation or migration changes. Compatibility is capability
based, not a comparison of identical development version strings.

## Risks / Trade-offs

- Old but continuous evidence can mislead → always show receipt age and the
  evidence-only footer; no claim of recent provider sampling.
- A last-report summary can hide earlier questions → report IDs/Task IDs and
  inspection commands, plus the explicit bounded-history limitation above.
- Many simultaneous Tasks lengthen the screen → wrapped blocks, complete JSON,
  no new pagination protocol for this small status feature.
- Terminal and application scopes could diverge → test server responses before
  rendering, including handover and the ended-coordinator exception.
- Read timing can race with a Task/seat change → expose ledger sequence and
  observation age separately; this snapshot authorizes no write.

## Migration Plan

Implement only after design review. Ship additive server/client support with
focused compatibility tests, then CLI/localized examples and documentation.
Deploy either client or server first: unsupported overview is explicit.
Rollback removes the view without any data rollback. Existing stored fixtures
must remain readable and unchanged. The proposed lasting rule is recorded in
[the ADR 0004 addendum draft](adr-0004-addendum.md); promote it during implementation.
See [screen examples](examples.md) for the eight-Member acceptance fixture.
