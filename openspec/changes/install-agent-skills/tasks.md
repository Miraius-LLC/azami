# Tasks

## 1. Canonical content and command alignment

- [ ] 1.1 Verify naming/identity prerequisites and reconcile guide-seated-agents stage 3/help/spec/tasks to skills read, with no unavailable command advertisement; review ADR 0006's concrete update guidance and document ownership.
- [ ] 1.3 Implement skills read and localized role/CLI presentation; verify offline stdout/exit zero and absence of identity/config writes, and document Japanese response handling and explicit invocation examples.

## 2. Safe local installation

- [ ] 2.1 Implement default provider detection and --agent selection using documented roots; test none/one/both providers, pre-mutation rejection of config overrides, shared-root symlinks, same-target links, linked files, legacy/repository collisions and uninspectable roots. Document the inspected scope and unsupported cloud distribution.
- [ ] 2.2 Implement owned manifests, per-destination staging and retained backup renames and mutation locks; test repeat install, same-version changed-content updates, interrupted renames without cleanup, foreign files, manual edits, added files and retargeted links without changing real user skill directories.
- [ ] 2.3 Implement status and uninstall; verify current/outdated/modified/foreign/duplicate/absent output, short update guidance and preservation of all retained backups and refusal of edited, foreign or linked installed files. Document that loaded conversation context requires a fresh session to disappear.

## 3. Workflow acceptance and verification

- [ ] 3.1 In disposable provider environments, verify each role appears once for separate standard roots; reject special/shared-root setups before changes, explicit-only activation works, and unrelated unseated work loads neither body. Record provider versions, actual roots and unsupported/blocked cases.
- [ ] 3.2 Reuse guide-seated-agents routine one-set and pre-release two-provider sets with Japanese/English split; verify correct role selection followed by explicit activation, Task creation, scope, progress blockers, reporting failure and evidence-based close. Keep delivery-only, display-only and installed-mode evidence separate. Verify a second distinct Task and a post-compaction Task, documented explicit reinvocation/rereading, and no stale scope or IDs. Mark unavailable compaction checks unexecuted. Reject example-body submissions and Operator credential searches.
- [ ] 3.3 Run relevant CLI/content/filesystem checks, required workspace checks, strict OpenSpec validation and git diff --check; record actual failures/skips and review no live skill directories or unrelated settings were changed.

## 4. Retention simplification (supersedes deletion recovery)

## 5. Text and cutover follow-up

## 6. Retain edited and interrupted skills

## 7. Read updated guidance from the executable

## Codex skill enablement

- [ ] With an installed Codex build, verify role skill discovery under active personal enablement rules. Cover explicit refusal before writes, provider-neutral installation skipping disabled roles, matching selectors, and preserved Codex configuration, including a linked config.
