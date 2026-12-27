# Tasks

## 1. Canonical content and command alignment

- [ ] 1.1 Verify naming/identity prerequisites and reconcile guide-seated-agents stage 3/help/spec/tasks to skills read, with no unavailable command advertisement; review ADR 0006's concrete update guidance and document ownership.
- [x] 1.2 Verify the [bundled role skills](../../../apps/cli/assets/skills/) and provider metadata. Parse both YAML frontmatters and both openai.yaml files, assert typed explicit-only fields, reject a malformed colon-bearing description, and test role descriptions, combined 350–550-word/90-line budgets and offline English role output.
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

- [x] 4.1 Replace delete/journal/cleaning recovery with staging and whole-directory retention renames. Verify old and temporary files survive every interrupted boundary and are reported on subsequent install.
- [x] 4.2 Verify edits after validation/rename survive, foreign/edited installed skills remain refused, and backup directories never enter provider discovery.
- [x] 4.3 Update localized output and documentation for retained paths and manual disposal; keep default uninstall ownership selection and linked-root guidance.
- [x] 4.4 Run focused and workspace checks; report actual skips and storage.rs line count against the original 459-line baseline.

## 5. Text and cutover follow-up

- [x] 5.1 Add courteous bounded requests with evidence-based acknowledgement; do not infer progress or a stall from silence alone.
- [x] 5.2 Explain unsupported cross-filesystem locations in documentation and typed localized errors; test classification without real mounts.
- [x] 5.3 Extract bundled command examples and test the current parser against an explicit unavailable-command inventory. Register a deferred all-commands parser acceptance test for the coordinated cutover.
- [x] 5.4 At the noun/Task/identity cutover, remove the unavailable-command inventory and run the all-commands parser acceptance test explicitly.

## 6. Retain edited and interrupted skills

- [x] 6.1 Generate and check the embedded stock revision list from canonical Git assets.
- [x] 6.2 Verify that install removes stock backups after success and preserves edited and interrupted directories.

## 7. Read updated guidance from the executable

- [x] 7.1 Verify one-time migration of unchanged full role skills, preservation of local edits, body updates between builds without reinstalling, and the combined reading budget.
