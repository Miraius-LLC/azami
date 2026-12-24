# Need review: Team names

**Recommendation:** Build Team names in Stage 2. Give each active Team a
short name within its Operator's scope, display it alongside the immutable
Team ID, and accept exact names as Team selectors. Ship a small rename
operation in the same slice so a bad initial name can be corrected while
work is active.

## Why the current commands are insufficient

- **Reported in daily use:** This review Task arrived with a full `run:…`
  identifier in both its inspection and reporting commands. Copying it works
  once the correct Team is known. When moving between Teams, the caller must
  first pick the right ID and then carry it into each explicit invocation.
  The coordinator also reported difficulty telling the liaison Teams apart.
  These are observations from the assignment, with no timing or error-rate
  measurement.
- **Confirmed in source at `99277feb`:** Creation derives the opaque Team ID
  from the start Command ID. `team list` currently emits the IDs and
  coordinator Node IDs, with null names in JSON. `team show` can inspect a
  chosen Team or show scoped results, and its status includes the Formation
  ID. A Formation identifies the shared definition. Two Teams started from
  one Formation in the same repository can therefore have the same Formation
  ID and coordinator Node. Seat omission helps with one verified context,
  while an explicit selector still matters when the caller has several.
  [ID derivation](../../packages/protocol/src/lib.rs#L30),
  [Team directory output](../../apps/cli/src/team_directory.rs#L36),
  [status fields](../../apps/cli/src/formation.rs#L652),
  [Member selection](../../apps/azami/src/main.rs#L235).
- **Assessment:** A name identifies the purpose of a particular Team before
  the caller opens its status. For example, two liaison Teams from one
  Formation could be named `liaison-docs` and `liaison-release`. A coordinator
  can choose one from the directory and use it in `--team`, even when both
  started from the same repository. Renaming preserves that Team's work when
  its purpose becomes clearer.

## Smallest useful contract

| Decision | Recommendation |
| --- | --- |
| Create and display | Use `team create NAME` for an explicit name. Keep the existing `--team` source selector and verified-seat defaults. Return the effective name and ID on create, and show both in `team list` and `team show`, including JSON. One spelling for the new name on create is enough. |
| Grammar and generated names | Use the proposed 1–63 ASCII bytes of lowercase letters or digits in segments separated by single hyphens. Reject invalid or occupied explicit names with a concrete correction. When omitted, use the valid Formation ID, then the first free `-2`, `-3`, and so on. Shorten the seed at a valid boundary when needed for the suffix. Require an explicit name if the Formation ID fails the grammar. Allocate the name atomically with creation. |
| Namespace | Make active names unique per Operator on the configured server, across repositories and Nodes. Release a name on close or rename. The same name under another Operator neither blocks creation nor appears as a conflict. This resolves the discrepancy between the research brief and the retained server-wide uniqueness wording. Directory visibility stays separate from permission to inspect or modify a Team. |
| Selection | Resolve an exact authorized name or an exact immutable ID, with `run:` disjoint from the name grammar. Omission keeps its existing own-context behavior. With two authorized matches after applying an already established context, stop before acting and require an explicit Team ID. Describe the ambiguity and point to `team list` for directory callers or `member show` for callers choosing among their own seats. Any candidates shown must already be visible to that caller. Unknown and unauthorized targets share the same refusal. |
| Rename | Require an explicit immutable Team ID, `--name`, and `--command-id`. Allow the current coordinator of that Team or its owning Operator. Record the previous and new names together with the immutable Team ID, authenticated actor, Command ID and normal event sequence and timestamp. Update the name reservation and receipt atomically. Keep Tasks, seats and existing delivery records attached to the same Team ID. |
| Retry and reuse | Pin resolved IDs for the duration of an operation and in generated retry commands. Return the originally recorded name and ID for an authorized matching create or rename retry, even if the current name differs. A fresh name lookup can select a new Team after reuse. Do not redirect an old name. If a caller lost the result and cannot identify the original Team, guide them to inspect the authorized list or known Team by ID before attempting another write. Requiring the ID on rename avoids replaying an uncommitted rename against a new holder of its former name. |

The current directory already filters on stored ownership. A pane can
legitimately contribute coordinator contexts for more than one Operator, so
per-Operator uniqueness still leaves a possible ambiguous lookup. Name
resolution must keep each operation's existing authorization. Names add no
cross-Team privileges.
[Directory authorization](../../packages/application/src/team_directory.rs#L38),
[research](../research/team-names.md#questions-for-design),
[retained Stage 2 design](../../openspec/changes/archive/2026-12-24-rename-run-to-team/design.md#stage-2-retained-design-constraints),
[CLI decision](../adr/0009-object-first-cli.md).

The review uses the December 15 decision to start 0.0.3 with a fresh ledger
and upgrade peers together. A backfill, mixed-version mode and old-name
aliases are outside the slice. Within the new ledger, replay must reconstruct
current names and preserve both past names and committed receipts. Machine
naming, Herdr titles and messaging can ship independently.

## If deferred

Use `team list` and `team show` with copied IDs. Showing Formation ID and
start context in the directory would help people scan it, and a local note
can map each purpose to its ID. Those aids still leave a manual mapping when
several Teams share a Formation and a Node. Single-seat omission does not
cover that case.

**Decision proposed:** Build naming and rename with the contract above.
The critical acceptance case is two active Teams from the same Formation on
the same Node. They must display and resolve separately, and renaming either
must preserve its history. Also check cross-owner name reuse, ambiguity
without a narrower context, and replay after name reuse. This was a
read-only source review. No implementation or runtime verification was run.
