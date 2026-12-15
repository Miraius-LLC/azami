# Tasks

## 1. Accept the new command forms

- [ ] 1.1 Verify the task create/close/cancel/reports implementation owned by
  rename-assignment-to-task matches the noun layout and new help; do not
  duplicate its implementation. Implement pane list and run status here,
  removing their replaced forms. Verify new paths, ordinary rejection
  without dispatch, argument values, global flags and the `--` terminator;
  update current workflow examples.
- [x] 1.2 Require server start/check-ready and worker start; expose hooks
  install/uninstall and remove the replaced action forms. Verify config
  forwarding, startup options, normal missing-action errors, and that
  explicit help starts no service. Update service and hook setup examples.
- [ ] 1.3 Preserve report, inbox, and private hook-receipt forms. Verify
  post-rename report/inbox arguments (including --task) and installed receipt
  handlers work without reinstalling hooks; old --assignment instructions
  follow the rename upgrade policy. Test unchanged actions from the
  mapping table with their existing arguments and input channels.
- [ ] 1.4 Rewrite recovery and retry command strings in CLI/Worker guidance,
  localized messages, and JSON diagnostics. Verify new paths and unchanged
  target/command identity, post-rename JSON fields, non-command values, error codes,
  retry safety, and exits with fixed fixtures. Reconcile owning spec
  references to removed command spellings without changing semantics.

## 2. Update help and deployment consumers

- [x] 2.1 Render Commands and Advanced from clap metadata with existing
  language selection and fallback. Verify English/Japanese listings,
  usage, and examples expose only supported paths. Check alignment with
  ADR 0009 and CLI conventions; keep domain/formation unchanged.
- [ ] 2.2 Keep apps/azami/Dockerfile ENTRYPOINT as azami server and change
  CMD to start --bind-address 0.0.0.0. Update deploy/compose.yaml healthcheck
  and readiness exec commands to azami server check-ready. Verify default
  startup, migrate through the unchanged ENTRYPOINT, check-ready, and an
  explicit CMD override that includes start using isolated image/Compose
  entry points. Document that startup CMD overrides must supply start;
  retain existing checks.
- [x] 2.3 Update .github/workflows/server-image-check.yml and other workflow
  or verification invocations using moved paths. Verify service startup,
  readiness, and shutdown checks still exercise their original contracts;
  document actual executed checks and any unexecuted workflow inspection.
- [ ] 2.4 Update current README, setup, configuration, operations, and agent
  integration guides using the proposal's upgrade checklist. Verify
  examples use supported paths; keep historical experiment/release records
  accurate to their version. Publish the breaking-change checklist in
  v0.0.3 release notes and the applicable changelog under docs/release.md's
  release process. Verify it covers external launchers, probes, containers,
  workflows, and automation, and names the unchanged agent entry points.
- [ ] 2.5 Coordinate member current placement with discover-member-identity.
  Verify integrated help shows it only when available; do not duplicate
  identity discovery, outputs, or authorization in this change.

## 3. Verify the integrated surface

- [ ] 3.0 Assemble this layout change and rename-assignment-to-task C+D
  as one integration candidate. Verify parser, Worker guidance, IDs,
  deployment commands and documentation together; merge them into develop
  in one integration, never as a half-switched public surface.

- [ ] 3.1 Run CLI smoke, localization, receipt-hook, new-path, and removed-
  path rejection tests with isolated fixtures. Verify no custom upgrade
  parser or redirect was added and existing operation coverage remains.
  Report actual results and skips.
- [ ] 3.2 Run mise run check and
  `mise exec -- .config/openspec-ci validate --all --strict`. Review the
  final diff for unrelated protocol, storage, or package changes and
  record outcomes before pushing.

## Workflow follow-up

- Review the proposal before implementation.
- Archive expose-formation-cli before applying this MODIFIED delta to the
  consolidated formation-cli spec. Reconcile concurrent changes to the
  same requirements and removed-path references in owning specs.

## Task naming boundary

The [rename-assignment-to-task change](../rename-assignment-to-task/proposal.md)
owns the domain, glossary, Ledger, protocol, and JSON rename.
That change implements task create/close/cancel/reports. This change owns
other command rearrangements and verifies those Task operations against
the integrated help and layout, without duplicating their implementation.

## Noun-switch implementation scope

See [verification.md](verification.md) for the mapping, executed checks and skips.

- 1.1: pane list and run status are implemented; Task operations remain owned
  by the later rename and their integrated verification is still pending.
- 1.3: report, inbox and installed hook-receipt entry points are preserved and
  tested. The --task/post-rename contract check remains pending the rename.
- 1.4: command strings and parser-tested recovery are updated; codes, exits,
  retry safety and non-command fields are preserved. Current owning-spec
  references are aligned; post-rename JSON checks remain integration work.
- 2.2: Dockerfile, Compose and parser checks are updated. Actual isolated image
  and Compose execution remains unchecked because no Docker daemon is available.
- 2.4 remains with the documentation candidate. No README or docs edits were
  made here. 3.0 remains required before merging this candidate into develop.
