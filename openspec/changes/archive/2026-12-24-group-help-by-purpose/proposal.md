# Proposal

## Why

Agents need to identify the object they act on and the next command without
learning obsolete syntax or human service-management details. Stage 1 now has
one authoritative command table in rename-run-to-team; help and skills must
follow it consistently.

## What Changes

- Follow the [Stage 1 table](../2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table), with team/member/task/pane/skills object navigation and verb descriptions in object help.
- Use task list/write/read, member show and team create/show/close; do not advertise removed forms or Stage 2 features. Display only canonical names, not hidden input aliases.
- Separate short -h from detailed --help. Use -v/--version, never -V. Describe options on a flag line followed by an indented explanation, including placement restrictions such as root-only --lang immediately after azami.
- End help with role-specific skills read commands, member show for unknown seats, and permission to skip rereading an already loaded skill.
- Include documented configuration, Worker log and environment-variable references in detailed help, without inspecting user settings or revealing values.
- Preserve Progress/Result distinctions, task wait --progress, safe missing-work diagnosis and independent fact-based evaluation.
- Align canonical skills and their draft copies, retaining scope/authority/retry safeguards, the coordinator's evidence-based specific acknowledgement and the 550-word budget.

## Capabilities

### New Capabilities

- purpose-oriented-help: Object-oriented, agent-focused short/detailed help. The historical capability name remains stable; it does not prescribe situation groups.

### Modified Capabilities

None among archived specs. rename-run-to-team owns command/default/authority
semantics and compatibility. This proposal owns help presentation and skill copy.

## Impact

This task edits design artifacts and skill Markdown only. Rust, locales and
Worker delivery implementation belong to the CLI owner; design contains proposed
English/Japanese catalog text for later integration. No services or user settings
are changed. New-agent evaluation remains pending with the coordinator.

## Closure

Keep the existing object help, clap-derived arguments, and bundled role skills as the current interface. The Stage 1 help layout proposal and draft skill copies are superseded. Keep checking that existing guidance leads to valid commands.
