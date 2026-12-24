# Need review for Team names

**Decision: build Team names.** Add an optional name at creation, an
explicit rename, and exact name lookup within existing authority. The
name describes one active Team and can change while its identity stays fixed.

## Why the existing commands fall short

The supplied daily-use case is repeatedly copying or typing an opaque Team
ID such as `run:example-team-001` and working out which Team a liaison intends
to contact. The identifier already targets the correct record when the caller
knows it. It carries no dependable clue about the Team's purpose. Two Teams
can work in the same repository from the same Formation, on the same Node,
with distinct work such as `release-acceptance` and `delivery-review`. Those
names are illustrative. A Formation name identifies the reusable definition,
so it can be the same for both. `team show` helps verify a selection once
the Team is known. Repeatedly inspecting several candidate IDs leaves the
liaison to maintain the same mapping elsewhere. An omitted selector is
useful from one's own seat and cannot express an intended peer Team.

The current `team list` prints Team ID and coordinator Node ID and sets
`team_name` to null in JSON. The directory returns only active Teams under
owners established by the caller's authority. A pane with separately
verified coordinator seats can bring more than one owner into its directory
view. The task brief supplies the daily-use examples. This review inspected
source and planning documents and ran no live workflow or workload trial.
[CLI directory](../../apps/cli/src/team_directory.rs#L36),
[directory scope](../../packages/application/src/team_directory.rs#L38),
[Team-names research](../research/team-names.md).

## Smallest version worth shipping

- **Create and display.** Accept `team create NAME` for the new name.
  `--team` still selects the source when a coordinator creates a follow-on
  Team. Keep `team create` without a name, with the result addressable by
  ID and label it as unnamed in directory and status output. Show names
  beside immutable IDs in `team list`, `team show`, and create/rename
  results. Skip the equivalent `--name` creation spelling and automatic
  Formation-seed allocation in the first version. This narrows the
  [retained Stage 2 design](../../openspec/changes/archive/2026-12-24-rename-run-to-team/design.md#stage-2-retained-design-constraints).
  A generated suffix adds little clue about which Team a liaison wants,
  and optional naming keeps the quick start available for every valid
  Formation ID.
- **Grammar and ownership.** Use 1–63 bytes of lowercase ASCII letters
  or digits in segments separated by single hyphens. Reject spaces,
  uppercase, repeated or edge hyphens, and overlength names without
  silently normalizing them. Names are unique among one Operator's
  active Teams across repositories and Nodes. Other Operators can reuse
  the same spelling independently. This supersedes server-wide
  uniqueness in the retained design and prevents cross-owner name
  conflicts from disclosing occupancy. Reject explicit duplicates
  atomically. Rename and Team end release the name. Use no redirects,
  prefixes, or fuzzy matches.
- **Resolve within authority.** Use the existing Team selector.
  Resolve an exact name only among active Teams the caller can select
  for that operation. An owning Operator resolves in their own namespace,
  and a Member operation retains the existing verified seat and role
  rules. A liaison's directory visibility does not grant new write
  authority. If two authorized matches remain across verified owner
  contexts, stop before acting. Explain that the name is ambiguous,
  list only authorized candidate IDs, and ask for an explicit Team ID.
  An absent or unauthorized match gets the same scoped message and
  `team list` guidance. An omitted target keeps the established own-seat
  behavior where allowed. Commands with irreversible effects still
  require an explicit target.
- **Rename and preserve identity.** Use
  `team rename TEAM --name NEW --command-id ID`, with an explicit Team
  name or ID and current coordinator or owning Operator authority.
  Keep the Team ID, Formation, seats, Tasks and Delivery records.
  Persist the initial name with creation. An effective rename appends
  an event with the old name or absence, the new name, and the normal
  Team ID, actor, timestamp and Command ID provenance. Reserve the new
  name and release the old one with the event and command result in one
  write. Repeating the current name for the same Team is a successful
  no-op. Treat an occupied name as a scoped conflict and ask for another
  name.
- **Pin the target and the command result.** Resolve once to the
  immutable ID and keep it through the write and retries. Recovery
  guidance for an uncertain rename carries the original Team ID and
  Command ID. A reused name can select its new owner only on a fresh
  invocation. A replay with a mismatched resolved target must fail
  instead of redirecting. Use the new v0.0.3 ledger and a single
  version as directed. No legacy name backfill or mixed-version
  execution is part of the first version.

Keep Herdr labels, machine names, titles and message delivery outside
this change. Names make the intended Team identifiable now. The later
liaison message workflow can use the same exact selector.

## If naming is deferred

Keep immutable IDs, show the Formation and coordinator Node alongside
each authorized Team, and make it easy to copy the exact `--team` selection
from `team list`. A shared liaison roster can add manual purpose labels.
That reduces typing and works when each Formation or Node has only one
Team. Parallel work under the same Formation still depends on a roster
that people keep synchronized. The small named Team feature removes that
recurring work and keeps addressing explicit.
