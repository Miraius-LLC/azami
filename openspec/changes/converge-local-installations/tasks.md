# Tasks

The [service](../../../apps/azami/src/worker_service/path_tests.rs), [hook](../../../apps/cli/src/hook_settings.rs), and [skill](../../../apps/cli/src/skills/tests.rs) tests cover repeat installation and ownership conflicts. The [acceptance inventory](../../../docs/reviews/v0-0-3-acceptance-evidence.md) records the Receipt and admission fixture results.

## 2. Stage 2: Activation and recovery

- [ ] On installed macOS and Linux candidates, verify fresh install, deliberate bootstrap, and repair with one managed parent, child, and Receipt listener. Preserve enrollment and foreign settings, refuse unsupported markers and child versions, and verify install/status recovery guidance.
- [ ] Qualify installed child replacement against the [activation acceptance suite](design.md#stage-2-activation-acceptance). Keep the listener and original Receipt, verify readiness before reopening admission, and confirm one input and one Receipt. Use the [Linux rehearsal and follow-up](../../../docs/experiments/server/operational-replacement-acceptance.md#linux-follow-up) as partial evidence.

## 3. Separate acceptance suites

- [ ] On matching installed macOS and Linux builds, exercise Claude Code and Codex hooks and verify the intended input, Receipt, Task, and Report. Reuse the [Windows installed walkthrough](../support-native-windows-worker/tasks.md#2-complete-a-task-from-an-owned-codex-conversation) for the manual workflow.

[Automatic-update eligibility](../../../docs/roadmap/v0-0-3.md#next-release-verification) is tracked for a later release.
