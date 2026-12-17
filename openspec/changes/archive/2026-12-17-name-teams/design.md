# Design

## Context

Stage 1 uses opaque `run:` IDs and the authorized directory leaves
`team_name` empty. The [Stage 1 command table](../../rename-run-to-team/design.md)
owns current syntax and names this change as the Stage 2 extension. This
design applies to the coordinated v0.0.3 launch with a fresh Ledger.
During development replacement, a recognized pre-naming Ledger receives
the empty name projection and triggers at startup. Existing Teams keep
their IDs and gain a name when an authorized actor renames them.

## Goals / Non-Goals

Make a Team recognizable and addressable by name from creation through
rename. Preserve the current ownership and verified seat model and retain
stable identities for writes and recovery. Machine names, Task titles, pane
labels and messaging have separate proposals.

## Decisions

### Command surface

| Form | Contract |
| --- | --- |
| `azami team create NAME` | `NAME` is mandatory new-name content. `--team NAME-OR-ID` selects the existing source for a seated coordinator, with the existing omission rule. Operator creation uses `--operator` and has no source. |
| `azami team rename TEAM --name NAME --command-id ID` | `TEAM` can be spelled as `--team TEAM`. A name can locate the target for inspection. A write requires its explicit immutable ID in every supplied target form, with identical IDs when both are supplied. Only the current coordinator for that Team or its owning Operator may start a rename. |
| `azami team close TEAM` | A name can locate the target for inspection. Closing requires an explicit immutable Team ID. Keep the existing authority, closure checks and Command ID behavior. |
| `azami team abandon-input TEAM` | A name can locate the target for inspection. Abandoning input requires an explicit immutable Team ID. Keep the existing Operator-only authority and evidence checks. |
| `azami team list` and `azami team show [TEAM]` | Show the current name and immutable ID. Directory rows retain existing visibility, filters and pagination. An authorized ID lookup can inspect a closed Team and its last recorded name. |

Creation has one spelling for the new name. `--name` is rename content and
adds no selector type. Expose the new forms in help and completion when
the commands work. ADR 0009 already covers these verbs and selector rules.

### Name allocation and selection

Use the grammar `[a-z0-9]+(-[a-z0-9]+)*` with a 1–63 byte bound. Reject
uppercase, Unicode, whitespace, consecutive hyphens, and leading or trailing
hyphens. Preserve the exact accepted spelling. The key is
`(operator_id, name)` among active Teams of this server. Use the stored
Operator identity, including for coordinator-created Teams. Formation IDs and
repository paths have no role in reservation. Other Operators cannot observe
whether a name is reserved in this scope. Closing a Team or successfully
renaming it releases the old name.

Use a single shared resolver. Treat the existing `run:` ID form as opaque
and preserve its existing validation. Apply the name grammar only to names.
Resolve a name by exact comparison in the operation's authorized context.
For Member-scoped commands, use only the verified seats and their supported
operations when selecting the acting Team. Return the name alongside each
eligible active Team ID in the verified discovery response to avoid guessing
the actor from an unauthenticated directory or requiring a Member credential
before its Team can be selected. For Operator commands, resolve within the
authenticated Operator's ownership. Keep normal authorization after
resolution, including verification of the live Member binding. A directory
row establishes visibility only. If a command already has an authorized
narrower Team context, apply it before checking ambiguity. Across two or
more matching contexts, return the authorized candidate IDs and stop. Never
pick the newest Team or one on the current Node. Names resolve to active
Teams. IDs also address previous records under normal authorization.

### Confirm irreversible Team targets before writing

Current and future irreversible operations that target a Team require
its explicit immutable ID on every write. This includes `team close`,
`team rename` and `team abandon-input`. A name in either target form
stops before dispatch and returns `team_target_id_required` when it can
identify a single Team authorized for inspection. Show that ID and offer
a read-only inspection command. Ambiguous names
keep the scoped ambiguity diagnostic. Conflicting positional and flag targets
keep the existing conflict diagnostic. The caller can also inspect a name
with `team show` before preparing a write. Verify the intended Team and
use its immutable ID with the chosen Command ID for the first write.
An explicit ID satisfies confirmation in terminals and scripts alike.
The server entry point accepts only the immutable ID for these writes,
including for direct callers. Bind the exact pair of Team ID and Command
ID before dispatch and keep it through retries. Name lookup never binds
a Command ID to a write. No separate confirmation flag is needed.

If a connection fails before a receipt exists, submitting the same
name-based line again still only offers inspection, even if that name
now resolves to another Team. The diagnostic must not suggest a write
of the newly resolved Team with the supplied Command ID. To retry, use
the original immutable ID retained with that Command ID. If that ID
cannot be verified, stop and inspect records of the original operation.
Resolving the current holder of the name is insufficient to establish
the original target.

The requirement applies to the operation's target. Task cancellation
already requires the immutable Task ID. A Team selector used only as
its context keeps the existing authorization and omission rules.

### Ledger, receipts and reuse

Record the initial name as a versioned creation fact in the same atomic batch
as the Team start and initial seats. For rename, append a versioned event with
the new name and the previous name when present. Replay checks the previous
name against the current projection, including absence for the first rename.
Use the existing ledger envelope for the immutable
Team ID, authenticated actor, timestamp, sequence and Command ID. A thin
active-name projection keyed by Operator and name enforces uniqueness and can
be rebuilt from those events and Team ends. Use the storage adapter's existing
writer fence on SQLite and PostgreSQL. Reserve or release names, append the
event and record its command receipt in that transaction.

For create, include the requested name and original source ID in the
command intent. For rename, use the following order under the writer fence.

1. Verify authority on the explicitly identified Team. An Operator must
   still own it. A Member must still hold that active Team's verified
   coordinator seat. Capture its placement Event ID when verifying the actor,
   using the server's ledger rather than an input field. Use the Event that
   most recently put the Member in that Role. Initial seating, an add,
   a move into the Role or a transfer to the Member creates a new
   placement. Recheck the verified placement at the write fence.
2. Check for a recorded Command ID before testing active state, current
   name or name availability for a new mutation. Record the placement
   Event ID as part of the Member rename's actor evidence. A Member
   receipt requires the same Member, Role and placement Event ID. A
   move away and back changes the Event ID even if the Member and Role
   match again. Deny replay as lost original seat authority on a
   placement mismatch. An unchanged placement can survive a credential
   refresh if the existing live binding checks pass. Match the
   authenticated actor, immutable Team ID and proposed new name.
   Return the original result on a match, including for the same
   owning Operator after Team close. Other intent conflicts reached
   by an authorized caller reveal no other command's data.
3. With no receipt, require an active Team. An authorized new rename on
   a closed Team returns `team_ended`. Reject a new command that proposes
   the current name and ask for a different name. Then validate the new
   reservation and commit the change.

After an uncertain rename, keep the original immutable Team ID, Command
ID, actor mode and new name. A Member from a closed Team or a lost
placement cannot retrieve a rename receipt under that authority.

### Diagnostics and release

| Code | Exit | Retry safe | What happened and next action |
| --- | ---: | --- | --- |
| `invalid_arguments` | 2 | No | Creation or rename stopped at input validation. Name the missing input, explain the grammar or that a new rename needs a different name, and show the verb's help. |
| `team_name_conflict` | 5 | No | The write could not reserve the requested name in the authorized Operator's active Teams. Choose another name and consult the verb's help. |
| `team_name_ambiguous` | 5 | No | The selector matched multiple authorized Teams. Show their immutable IDs in deterministic order. Tell the caller to replace the existing positional Team or `--team` value with one ID. If both forms were supplied, replace both consistently or keep one form. |
| `team_name_not_found` | 5 | No | The selector found no active Team visible for this command. Offer `azami team list` when directory access is established, retaining `--operator` for an Operator. Otherwise offer `azami member show`. |
| `team_target_id_required` | 2 | No | The name was resolved for inspection and the named Team operation was not submitted. Inspect the matched Team by ID. For recovery, use only the verified ID from the original attempt. |

For ambiguous names, use the same scoped inspection command and escape the
authorized IDs in terminal prose. Reuse existing permission, conflict and
uncertain-outcome classifications for their respective write failures.
Keep user input and foreign Team metadata out of diagnostics. Update English
and Japanese text, English JSON and the CLI failure table in implementation.

After an uncertain write, report the pinned Team ID and original Command ID.
Offer `azami team show --team ORIGINAL_ID`, preserving `--operator` if the
original invocation used it. The status view shows current state. Establish
that the specific command succeeded from its recorded result or a verified
record for that Command ID. If a Member no longer has the original seat,
stop and ask the owning Operator to inspect
`azami team show --operator --team ORIGINAL_ID` in their own terminal.
The CLI keeps Member authority on that attempt. Operator inspection does
not turn a Member's command into an Operator retry. If the available
records do not establish the outcome, continue to treat it as uncertain.
Use the existing `quote_shell_word` helper for IDs embedded in
`next_commands`.

Start with the new ledger. Install matching CLI, Server and Worker versions
before enabling naming. Keep the storage adapter's compatibility declaration,
binding generation and replay checks for the new format. This release has no
name backfill, older-ledger import or mixed-version operation.

## Risks / Trade-offs

Active names can be reused across Operators and after close or rename.
This keeps the namespace usable and makes a name a current address. Stable
target IDs eliminate that ambiguity in command recovery and historical reads.
