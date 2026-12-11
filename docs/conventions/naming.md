# Naming conventions

## Product name

Write Azami in prose, headings, and link labels, including changelog
entries. Keep `azami` lowercase in commands, CLI output, crate names, paths,
code, configuration keys, logs, and URLs.

## Files, directories, and crates

Use lowercase kebab-case for file and directory names by default. A single word
is all lowercase. This applies to crate directories, documentation, configuration,
and scripts, such as `packages/plugin/`, `naming.md`, `release-config.toml`,
and `check-workspace.sh`. Use the filename required by a tool or repository
convention where applicable, such as `Cargo.toml` or `README.md`.

Use snake_case for every `.rs` filename and for Rust module directories. This
includes modules under `src/` and Rust code under `src/bin/`, `tests/`,
`benches/`, and `examples/`. For example, use `src/formation_run.rs`,
`src/formation_run/dispatch_event.rs`, `src/bin/inspect_member.rs`,
`tests/claim_assignment.rs`, and `examples/start_formation.rs`.

Use kebab-case with the `azami-` prefix for Cargo package names, such as
`azami-formation`. Use snake_case for their Rust names in code, such as
`azami_formation`.

Prefix internal helper files with `_` and keep the case required by the file
type, as in `_check-config.sh` or `_test_support.rs`. Where existing names vary,
follow the surrounding convention and save any bulk rename for a separate change.

When a module's unit tests have their own file, put them in a sibling directory
named after the module. For `src/formation_run.rs`, use
`src/formation_run/tests.rs` and declare `#[cfg(test)] mod tests;` in
`src/formation_run.rs`.

## Documentation filenames

| Document | Filename pattern | Example |
| --- | --- | --- |
| Architecture decision record (ADR) | `NNNN-kebab-title.md` | `0001-architecture.md` |
| Review | `YYYY-MM-DD-kebab-title.md` | `2026-12-06-naming-review.md` |
| Other documentation | `kebab-title.md` | `database-compatibility.md` |

Use date prefixes only for review documents.

## Rust identifiers and domain terms

Use PascalCase for types (`AssignmentStatus`), snake_case for functions,
variables, and modules (`claim_assignment`, `member_id`, `formation_run`), and
UPPER_SNAKE_CASE for constants (`MAX_MEMBERS`).

Use the terms in [CONTEXT.md](../../CONTEXT.md) in code and documentation.
Spell out names such as `assignment` and `coordinator` and use established terms
consistently.
