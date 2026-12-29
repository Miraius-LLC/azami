# Tasks

## 1. Canonical content and command alignment

- [x] 1.3 Implement skills read and localized role/CLI presentation; verify offline stdout/exit zero and absence of identity/config writes, and document Japanese response handling and explicit invocation examples. Verify help advertises only available commands.

## 2. Safe local installation

- [x] 2.2 Implement owned manifests, per-destination staging and retained backup renames and mutation locks; test repeat install, same-version changed-content updates, interrupted renames without cleanup, foreign files, manual edits, added files and retargeted links without changing real user skill directories.
- [x] 2.3 Implement status and uninstall; verify current/outdated/modified/foreign/duplicate/absent output, short update guidance and preservation of all retained backups and refusal of edited, foreign or linked installed files. Document that loaded conversation context requires a fresh session to disappear.

## 3. Workflow acceptance and verification

- [x] 3.3 Run relevant CLI/content/filesystem checks, required workspace checks, strict OpenSpec validation and git diff --check; record actual failures/skips and review no live skill directories or unrelated settings were changed.

## 4. Retention simplification (supersedes deletion recovery)

## 5. Text and cutover follow-up

## 6. Retain edited and interrupted skills

## 7. Read updated guidance from the executable

## Codex skill enablement

The remaining qualification is in the [next-release verification list](../../../../docs/roadmap/v0-0-3.md#next-release-verification).
