# Proposal

## Why

“Run” does not readily suggest the team of agents being coordinated. Use Team
consistently in the public workflow, and let agents inspect themselves or a
specific Member without learning a second status model.

## What Changes

- **BREAKING**: replace `run` with `team`, `--run` with `--team`, and
  `member current` with `member self`; do not retain aliases.
- Adopt Team in the glossary, domain types, and public structured output while
  retaining readable stored data and the existing transport contract.
- Add `azami member show --member MEMBER_ID` using the authorized single-Member projection
  owned by `show-run-member-status`.
- Add `team list` as a directory of all active same-Operator Teams, with explicit
  Operator/coordinator access and no ordinary-Member access. Include all Nodes
  on that server and the coordinator's readable Node name, not pane/session data.
- **BREAKING**: replace root `report` with `task report` and root `inbox`
  with `member inbox`, without compatibility aliases.
- Reserve `member coordinator [--team TEAM]` and `member list [--team TEAM]` for Team-scoped
  discovery; both default to the uniquely resolved own Team and stop
  on missing or ambiguous seats. Coordinator discovery uses the same-owner policy; member list authorization
  awaits the separate investigation.
- **BREAKING**: standardize five identity/authority options and primary-target positional
  shorthand, default seated
  agent actions to self, require explicit --operator for Operator mode, and
  infer omitted Tasks only from a unique owned Task. Remove --as-member and
  --as-team; derive the actor from a verified seat.
- Add start --name, unique active Team names with Formation-id defaults and
  suffixes, team rename --name with command replay, and name-or-ID selectors.
  Preserve immutable IDs; add versioned naming events and compatibility gates.
- Add optional task create --title and nullable titles in authorized Task lists
  and team status; future Herdr labels remain outside this implementation.
- Add --machine name-or-ID filtering to team list and pane list, readable
  worker join --name defaults, and worker rename with immutable Node identity.
- Amend ADR 0009 for Team, self, and the targeted Member read.

## Capabilities

### New Capabilities

- `team-interface`: Team terminology, public command/output cutover, compatibility
  boundaries, targeted Member inspection, and the active-Team directory.

### Modified Capabilities

None. Existing lifecycle semantics and Formation definitions do not change;
new naming facts are additive and versioned.

## Impact

CLI/parser/help/locales, domain and application identifiers, explicit storage and
protocol adapters, JSON/error rendering, skills, Worker guidance, documentation,
completion, and consumers of structured output. No new lifecycle. The directory
adds a narrowly defined cross-Team metadata permission and an additive protocol
capability; existing per-Team permissions remain unchanged.
Depends on `show-run-member-status` for the row projection and visibility policy.
This proposal is design only; current executable documentation remains accurate
until implementation lands.
