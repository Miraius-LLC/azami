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
- Add `team list` as a server-wide directory of all active Teams, with explicit
  Operator/coordinator access and no ordinary-Member access.
- **BREAKING**: replace root `report` with `task report` and root `inbox`
  with `member inbox`, without compatibility aliases.
- Reserve `member coordinator [--team TEAM]` and `member list [--team TEAM]` for Team-scoped
  discovery; both default to the uniquely resolved own Team and stops
  on missing or ambiguous seats. Authorization awaits the separate investigation.
- **BREAKING**: standardize named Team/actor/target selectors, default seated
  agent actions to self, require explicit --operator for Operator mode, and
  standardize Task selection on --task.
- Amend ADR 0009 for Team, self, and the targeted Member read.

## Capabilities

### New Capabilities

- `team-interface`: Team terminology, public command/output cutover, compatibility
  boundaries, targeted Member inspection, and the active-Team directory.

### Modified Capabilities

None. Stored lifecycle semantics and Formation definitions do not change.

## Impact

CLI/parser/help/locales, domain and application identifiers, explicit storage and
protocol adapters, JSON/error rendering, skills, Worker guidance, documentation,
completion, and consumers of structured output. No new lifecycle. The directory
adds a narrowly defined cross-Team metadata permission and an additive protocol
capability; existing per-Team permissions remain unchanged.
Depends on `show-run-member-status` for the row projection and visibility policy.
This proposal is design only; current executable documentation remains accurate
until implementation lands.
