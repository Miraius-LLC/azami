# Stage 1 command surface guard

Base: `df35d76`. The coordinator corrected the removed-form list: `member add`
remains canonical. The authoritative command table is checked by a regression
test. No other conflict with its Stage 1 table was found.

Scope and exclusions have one owner, `xtask/src/command_surface.rs`; the development
guide links there. Rust is parsed with syn rather than scanning rejection tests
as published help. syn and proc-macro2 already exist in the lockfile; the tooling
adds direct dependencies and span locations to report actionable source lines.
No application, package or domain Rust source was changed.

## Verification

- Guard unit tests: 7 passed, including normal prose/identifier boundaries,
  canonical commands, historical exclusions, Rust test-only configuration,
  literal/macro templates and isolated Git discovery.
- Full xtask tests: 48 passed, 2 existing tests ignored. After refining release
  record classification, the seven guard tests passed again.
- The initial compile failed on an inferred attribute-slice type; the first live
  scan exposed a TOML document parsing mistake. Both were fixed. Clippy also
  identified a collapsible conditional during refinement, fixed before commit.
- Final focused clippy, workspace formatting and `git diff --check`: exit 0.
  Final guard tests: 7 passed. `mise run check`: expected exit 1 at the guard.
- The direct guard and `mise run check` fail as required: 470 distinct
  file/line/form findings in 59 files. Distribution: active OpenSpec 248, docs 158,
  locales 38, skill assets under apps 21, Unreleased changelog 3, TODO 2.
- Workspace check stops at this new guard, so downstream workspace clippy/tests,
  figures and OpenSpec validation were not executed by that invocation.
- No service, settings, live delivery or OS integration operations were performed.

Reproduce the actionable file/line list with `cargo xtask check-command-surface`.
The corresponding content changes belong to the other cutover workstreams;
this change intentionally does not suppress their failures.
