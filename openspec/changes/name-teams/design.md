# Design

## Context

Stage 1 uses opaque `run:` IDs and the authorized directory leaves
`team_name` empty. The [Stage 1 command table](../rename-run-to-team/design.md)
owns current syntax and names this change as the Stage 2 extension. This
design applies to the coordinated v0.0.3 launch with a fresh ledger.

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
| `azami team rename TEAM --name NAME --command-id ID` | `TEAM` can be spelled as `--team TEAM`. An explicit name or immutable ID is required. When both target forms are supplied, require the same resolved ID. Only the current coordinator for that Team or its owning Operator may rename it. |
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

Use a single shared resolver. An immutable ID is unambiguous by syntax, while
a name resolves by exact comparison in the operation's authorized context.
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

### Ledger, receipts and reuse

Record the initial name as a versioned creation fact in the same atomic batch
as the Team start and initial seats. For rename, append a versioned event with
the previous and new names. Use the existing ledger envelope for the immutable
Team ID, authenticated actor, timestamp, sequence and Command ID. A thin
active-name projection keyed by Operator and name enforces uniqueness and can
be rebuilt from those events and Team ends. Use the storage adapter's existing
writer fence on SQLite and PostgreSQL. Reserve or release names, append the
event and record its command receipt in that transaction. Recheck ownership,
authorization and active state within the write fence. Reject a new command
that proposes the current name and direct the caller to choose a different
name. This avoids recording an event with identical old and new values.

Resolve the target once for dispatch and retain its immutable ID across
authorization, write and recovery. Match recorded commands by the existing
actor, canonical Team ID, and input intent. For create, match the requested
name and original source ID as part of intent. For rename, compare the new
name with the recorded request before checking current-name or availability
conditions. Return the original recorded result, with the name and ID as of
that result, subject to the existing actor verification rules. A reused
Command ID that now resolves to a different Team conflicts without a write.
If only the original name was supplied and it no longer resolves, recover by
the immutable ID identified in the original invocation or verified history.
On an uncertain outcome, show the pinned Team ID and Command ID and direct the
caller to inspect the Team before retrying. Use the same ID and inputs on
retry. Name reuse is allowed for fresh operations, so unattended callers
should retain immutable IDs before issuing a write they may need to retry.

### Diagnostics and release

| Code | Exit | Retry safe | What happened and next action |
| --- | ---: | --- | --- |
| `invalid_arguments` | 2 | No | Creation or rename stopped at input validation. Name the missing input, explain the grammar or that a new rename needs a different name, and show the verb's help. |
| `team_name_conflict` | 5 | No | The write could not reserve the requested name in the authorized Operator's active Teams. Choose another name and consult the verb's help. |
| `team_name_ambiguous` | 5 | No | The selector matched multiple authorized Teams. Show their immutable IDs in deterministic order and instruct the caller to pass one with `--team`. |
| `team_name_not_found` | 5 | No | The selector found no active Team visible for this command. Offer `azami team list` when directory access is established, retaining `--operator` for an Operator. Otherwise offer `azami member show`. |

For ambiguous names, use the same scoped inspection command and escape the
authorized IDs in terminal prose. Reuse existing permission, conflict and
uncertain-outcome classifications for their respective write failures.
Keep user input and foreign Team metadata out of diagnostics. Update English
and Japanese text, English JSON and the CLI failure table in implementation.

Start with the new ledger. Install matching CLI, Server and Worker versions
before enabling naming. Keep the storage adapter's compatibility declaration,
binding generation and replay checks for the new format. This release has no
name backfill, older-ledger import or mixed-version operation.

## Risks / Trade-offs

Active names can be reused across Operators and after close or rename.
This keeps the namespace usable and makes a name a current address. Stable
target IDs eliminate that ambiguity in command recovery and historical reads.
