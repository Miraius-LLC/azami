# Tasks

## 1. Stage 1 — Recover commands across a short interruption

- [ ] Run the [Stage 1 acceptance matrix](design.md#stage-1-acceptance) on disposable PostgreSQL 19/SCRAM. Complete five same-build Server swaps on local HTTP and five on remote verified HTTPS with zero failed commands, duplicate or missing effects, or manual recovery. Record negative cases separately and run strict OpenSpec and workspace checks on the candidate.

The [Linux follow-up](../../../docs/experiments/server/operational-replacement-acceptance.md#linux-follow-up) records one HTTP Server swap and one HTTP Worker child swap, earlier TLS and generation-permit evidence, and same-build SQLite restore. The [Linux rehearsal](../../../docs/experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) covers quiescent PostgreSQL backup and restore with original IDs and Receipts. Exact-candidate restore stays in the [release cutover checks](../../../docs/roadmap/v0-0-3.md#completion-criteria). The [acceptance inventory](../../../docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) records the Prepare, Execute, and reply-loss controls.

Windows seated status and typed capability refusal belong to the [installed Windows workflow](../support-native-windows-worker/tasks.md#2-complete-a-task-from-an-owned-codex-conversation). Previous-build swaps and cross-version Event activation are in the [next-release verification list](../../../docs/roadmap/v0-0-3.md#next-release-verification).
