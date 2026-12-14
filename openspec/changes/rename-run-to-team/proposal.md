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
- Add `azami member <member-id>` using the authorized single-Member projection
  owned by `show-run-member-status`.
- Add `team list` as a server-wide directory of all active Teams, with explicit
  Operator/coordinator access and no ordinary-Member access.
- Keep the placement of report/inbox explicitly undecided: retain the short
  roots, or move them under task. Decide before the public cutover.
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
