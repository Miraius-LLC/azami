# Tasks

Only Stage 1 is tracked here. Completing these tasks closes this change;
Stage 2 is a separate change and is not an archive prerequisite.

## 1. Stage 1: daily build identity

- [ ] 1.1 Set workspace and all workspace lock entries to 0.0.3-dev; verify locked version consistency and document the post-stable next-dev bump without changing historical records.
- [ ] 1.2 Add shared build identity and development --version output, preserving exact stable output; verify clean/dirty/unknown, malformed config independence, Git-free builds and the complete/partial override table in design.md, documenting unknown fallbacks.
- [ ] 1.3 Add cheap per-build identity discovery with write-on-change generated metadata; verify linked worktrees, commit-only changes, clean/dirty transitions, untracked files, ignored output and repeated unchanged tuples. Confirm unchanged metadata does not trigger recompilation; normal changed source still compiles. Do not use clean/full rebuild as invalidation.

## 2. Stage 1: running process logs

- [ ] 2.1 Log build_identity with role, PID, explicit UTC startup time, version, commit and source state in server/Worker launch paths; verify default visibility and no false startup records for readiness, migration or enrollment commands.
- [ ] 2.2 Document saved stderr, service journal and existing container logs, including the build_identity marker and matching process/time; verify a retained record identifies the original process after executable replacement. Missing logs mean unknown; no RPC or Ledger changes.

## 3. Stage 1: mandatory publication guard

- [ ] 3.1 Add validation immediately after release workflow checkout and before dist host --steps=create; verify every publishing path depends on success and regenerated workflow retains that ordering. Preserve nonpublishing PR planning and document local pre-push checks as supplemental.
- [ ] 3.2 Test negative cases without publishing: matching dev tag/manifests, stable tag with dev workspace, differing stable tag/workspace, differing or missing workspace lock entry, unreadable/malformed version files, and unsupported RC tag. Each must prevent all release creation. Add a matching stable positive case and verify unchanged Homebrew stable comparisons/plugin baseline selection.

## 4. Stage 1: completion

- [ ] 4.1 Run focused identity/log/publication-guard checks and the workspace check on supported platforms; record failures/skips and verify unchanged protocol/Ledger contracts, OpenSpec strict validation and final diff. Stage 1 can close here without RC support.

## Workflow follow-up

- Propose Stage 2 separately: RC tag acceptance and resolver support, official RC archive metadata, Docker metadata injection, prerelease/not-latest assertions and image approval/channel regression checks. Use the retained workflow survey; do not enable RC publication until those checks pass.
- Publication and binary replacement/rollback remain separately authorized work.
