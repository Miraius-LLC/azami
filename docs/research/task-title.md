# Task titles

Source inspection at `99277feb`. The Stage 2 command table calls for
`task create --title` and authorized list/status display. The TODO puts
`TEAM|MEMBER|TITLE` pane labels in the later Herdr integration
(`openspec/changes/rename-run-to-team/design.md:95–104`, `TODO.md:17–27`).

## Current behavior

| Surface | Source evidence |
| --- | --- |
| Create and Ledger | A Task has ID, Member, summary, editable paths and acceptance criteria. `--summary` supplies the work description and the domain requires it to be nonblank. There is no separate title. The RPC carries `summary`, and the Ledger codec explicitly maps it through the `assignment_issued` payload. The Delivery registration references the Task and binding (`domain/formation/src/lib.rs:42–63`, `apps/cli/src/formation.rs:837–898`, `packages/protocol/proto/azami/v1/formation.proto:684–702`, `packages/storage/src/ledger/v1.rs:390–397,562–574,793–801`, `packages/storage/src/ledger.rs:2691–2721`). |
| List and show | `task list` is scoped work and notices, with issue/handover rows carrying the summary from the Task projection. The server maps that value into the inbox RPC and the CLI prints it in text and JSON. `team show` has open-Task rows where the caller has that view. Those rows carry IDs and report state. The current Task command tree has no `task show`, and `task read` pages through reports (`packages/application/src/run_reads.rs:742–779`, `apps/server/src/formation_reads.rs:340–368`, `apps/cli/src/formation.rs:1540–1592`, `packages/application/src/member_status.rs:16–32,98–120`, `apps/cli/src/lib.rs:153–171`). |
| Delivery | The create handler puts the summary in `Message.body` via `task_offer`. Initial dispatch, recovery and reoffer share that constructor. The Worker renders the localized Team, Member and Task ID header and command guidance, appends the body, then appends the Delivery frame (`apps/server/src/run_commands.rs:495–568`, `apps/server/src/workers/registry/recovery.rs:290–305`, `apps/server/src/workers/registry.rs:1148–1175`, `apps/worker/src/delivery.rs:1101–1144`). |

## Smallest complete proposal

Add optional `--title TEXT` to `task create`, alongside `--summary`. The
title identifies work at a glance and the summary continues to carry the
instructions. Reusing the summary would apply a label-length limit to
work instructions. Requiring a title would make each create caller
supply another value. Deriving one by clipping the summary could expose
the first line of detailed instructions in a pane label and produce
similar labels for unrelated Tasks.

- Trim surrounding whitespace and accept 1–48 Unicode scalar values
  after trimming. Allow Japanese, other languages, spaces and ordinary
  punctuation. Reject control characters, Unicode line and paragraph
  separators, bidirectional formatting controls, and ASCII `|` in
  submitted text. Reserve the pipe as the field separator in future
  labels. Reject an explicitly blank value. The proposed 48-character
  limit bounds the input and leaves room for an informative phrase. Pane
  column width is a separate budget.
- Omission records no title. Show the Task ID and summary as today.
  A future pane label can use `TEAM|MEMBER` when no title is available.
  Titles may repeat and do not participate in target resolution. Keep
  the selector set, authenticated default actor and explicit create
  recipient rule. Titles are set at creation only in this slice.
  Revisit an explicit `task rename` with an explicit Task target if
  correction becomes a recurring need.
- Validate from a shared typed rule at the CLI and server. For invalid
  input, name `task create --title`, explain the failed rule, and point
  to `azami task create --help` and a correction without echoing the
  rejected value. Reject before recording the Task or reserving Delivery.
  A normalized title, including absence, belongs to the Command ID's
  recorded intent. A corrected title after a confirmed validation failure
  is a fresh attempt. An uncertain outcome requires reconciling the
  original ID and inputs first.
- Add one optional field to the create RPC, domain Task and issue-event
  payload through the storage codec. Read it into the existing Task
  projection. A fresh v0.0.3 Ledger and aligned binaries are the rollout
  assumption. Use the repository's event-format policy for new writes
  and maintain replay and retry correctness for those writes. No separate
  title table, backfill or mixed-version negotiation is needed for this
  scope. An identical normalized retry returns the original result.
  Changing the title under the same Command ID is an intent conflict.
- Carry the title through the existing authorized work rows in
  `task list` and open-Task rows in `team show`. Display it beside the
  ID when present and expose it as a separate optional JSON field.
  Preserve summary, cursor and visibility rules. Notice-only rows may
  omit it. Defer `task show` until there is a distinct single-Task detail
  need. Such a read would use the same projection and authorization.
- Put the title on its own line before the unchanged summary in the
  shared work-offer constructor. This preserves the current Message
  shape and gives initial delivery, recovery and reoffer the same body.
  Keep the Worker header, frame and report commands ID-based. The future
  pane integration would read the structured title from authorized Task
  state.

## Herdr label budget

The [local source review](herdr-picker-and-labels.md#observed-behavior-and-source-evidence)
distinguishes the stored manual label, effective title and verified seat
identity. In Herdr v0.9.5 the pane rename handler trims the supplied label
and sets or clears it, with no explicit length cap in that handler. Its
border renderer clips the effective label to pane width minus four display
columns. For example, a 40-column pane gives 36 columns. The prefix
`azami|member-4|` uses 15, leaving at most 21 display columns for the
title including any ellipsis. The same limit can fit fewer wide
characters. [Rename handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1436)
and [border renderer](https://github.com/herdrdev/herdr/blob/v0.9.5/src/ui/panes.rs#L25).

Clip the suffix by display width in the later integration, preserving the
prefix where it fits and the full stored Task title. Quote the whole label
if passed as a shell argument. Treat it as display metadata only. For a
first automatic label policy, include the title when one seated context
and exactly one titled open Task unambiguously identify what to show.
With multiple open Tasks in one context, show the Team and Member only.
With multiple seated contexts in one pane, leave the label as observed.
Manual-label ownership and pane/session rechecks belong to that later
integration. The Task write should not depend on a successful pane rename.

## Verification to require during implementation

Cover omission, blank input, the length boundary, Japanese text, forbidden
separators and control characters. Check that an accepted title survives
Ledger replay and handover, appears only in authorized text and JSON
views, and reaches both initial and recovered work offers. Retry the same
Command ID with the same title and with a different one. Confirm the
second form never appends or dispatches work. The title slice needs no live
Herdr test. Test narrow panes and multiple Tasks when adding labels.

This note used source inspection only. No test, timing trial or live
Herdr rename was run.
