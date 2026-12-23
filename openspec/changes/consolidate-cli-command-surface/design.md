# Design

## Context

The CLI inventory found duplicate selectors in the clap tree and
normalization, stale code-enrollment advice in both product catalogs, and
an old-peer negotiation branch in shared Formation entry. Current
`target list` also has an authorized unseated native path. Removing its
command without moving that path would break first seating.

## Goals / Non-Goals

- Use the smaller parser, guide, generated command, and completion surface
  in the same commit. Matching builds are the only deployment combination.
- Preserve canonical Ledger IDs, seat and audience authority, the Command
  ID reconciliation path, and matching-version non-Unix behavior.
- Leave Operator commands, `--operator`, credentials, and RPC policy to
  the separate Operator change. Only update the Node ID diagnostic.
- Keep `hook-receipt`, `team abandon-input`, `worker forget`, and
  same-Node `worker join --replace`.
- The separate Herdr picker migration owns the popup, its command, and
  its integration. Leave `herdr-picker-popup` and `herdr_picker` outside
  this change.
  Keep frozen upgrade evidence, old-command rejection tests that protect
  the current boundary, and current Ledger readers.

## Decisions

### Proposed syntax for naming review

Confirm new and renamed commands against the shared CLI verb conventions
before changing the parser. The spellings below are proposals until that
review settles them.

| Intent | Current syntax after the cut |
| --- | --- |
| Read, write, or wait for a Task | `task read [TASK]`, `task write [TASK]`, `task wait [TASK ...]`. Acting scope stays `--team`. |
| Create, close, or cancel a Task | `task create MEMBER`, `task close TASK`, `task cancel TASK`. |
| Add, delete, move, or show Members | `member add ROLE@LABEL ...`, `member delete MEMBER ...`, `member move ROLE=MEMBER ...`, `member show [MEMBER]`. Keep distinct creation of a role through `--new-role`. |
| Select the Team being listed, shown, or changed | `member list [TEAM]`, `team show [TEAM]`, `team rename TEAM-ID`, `team close TEAM-ID`, `team abandon-input TEAM-ID`. The rename destination still uses `--name`. |
| Select a source Team while creating a Team | `team create NAME --team SOURCE`. The source differs from the positional name. |
| Address or reconcile a Message | `message write member SELECTOR`, `message write coordinator`, `message write TEAM`, `message write @all-coordinators`. Preserve the separate read-only `message write --command-id ID` invocation and its explicit scope. |
| Read sent Messages | `message list [--undelivered]`. |
| Discover panes and seating targets | `pane list`; keep existing machine and authority selectors. |
| Register or replace a Worker | `worker join SERVER` or `worker join SERVER --replace`. |

Delete both target inputs when one is a hidden copy of the other. Strip
the retired Team seating subcommand and explicit acting-Member flag plumbing while
retaining the atomic seating-plan operation used by Member verbs. Any
selected, verified Member that still lives in application data remains
an authority value, not a parser field. Remove plural object names,
plural help topics, and every `ls` alias, including the inherited Pane
list alias. Keep independent output and recovery options. Move
`--config` to the Worker actions that consume a deployment file
(`start`, `join`, `install`). The syntax of the separately owned
revocation command stays with the Operator change.

Use a single positional Message selector. The proposed explicit
exact-Member spelling is `member id=MEMBER-ID`. It maps to the existing
exact-Member destination and never consults a Role when the ID is absent.
All other selectors retain the current Member-first, unique-Role
fallback. Use the exact spelling in generated instructions when using a
bare identifier could redirect the Message. An announcement uses the
proposed reserved operand `@all-coordinators`. The leading character
places it outside the Team-name and Team-ID grammars. Both announcement
flag spellings are removed. Existing selected Team, audience authority,
body, and lookup rules apply. No new wire shape is required for these
spellings.

### Move discovery without widening scope

Adapt `pane list` at the existing CLI entry point. Seated and authorized
Operator inventory keeps its scope and readiness information. An owned
unseated caller gets its existing enrolled target query with positive
caller recheck and eligible-only filtering, including the current
launch. Share the projection where possible instead of serializing a
second inventory and reading it back. The canonical command must expose
the target identifier in terminal and JSON output for callers that
previously consumed target list. Use the same verified publisher and
visibility checks. For Windows, keep the existing platform entry and
scope rules.

### Correct reachable diagnostics before deleting dead catalog entries

Guide HTTP enrollment to HTTPS and live code approval. For a different
saved origin, give original-origin recovery or the documented separate
profile procedure. Do not offer same-origin `--replace` or recommend
forgetting credentials to solve an origin mismatch. For a malformed
Worker revocation ID, refer to current Worker status or enrollment
output. Do not alter revocation authorization. Verify old Fluent keys
against their Rust and Fluent references, then delete the unused
pairing-only variants, prompts, and tests that only instantiate them.
Keep the piped-secret refusal and current protected credential tests.

### Remove old-peer handling at the route boundary

Existing shared callers already select an intent before entry. Replace
the `Unimplemented` legacy Handshake and the old error-text match in
`packages/client/src/formation_entry.rs` with current route diagnostics.
Inventory every caller of the optional Prepare result before removing the
old-success sentinel. For Unix Task wait, only remove the standalone
branch after tracing successful and unsuccessful Prepare results from a
matching peer and pinning the behavior in tests. Rename or compile-gate
the reader so Windows and other non-Unix builds still use the supported
independent path. Preserve wait deadlines, cursors, scope rechecks,
renewal, and replay protections.

## Risks / Trade-offs

Scripts, examples, help, and completion material need to move with these
breaking changes. Update guidance and tests in the same implementation
commit, with no transitional alias. Reconcile the conflicting alias,
duplicate-target, and accepted-long-form text in the existing
`rename-run-to-team`, `group-help-by-purpose`, and
`shorten-cli-references` artifacts or their current normative owners.
Historical before-and-after examples are evidence of the cut. They
remain distinct from examples intended for the current release.
