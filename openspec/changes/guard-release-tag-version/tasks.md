# Tasks

## 1. Pre-push checks

- [x] 1.1 Route Git ref updates through the pre-push hook.
- [x] 1.2 Compare release tags with the committed Cargo versions and report mismatches in English.
- [x] 1.3 Document when the version check and shared workspace check run.

## 2. Verification

- [x] 2.1 Test matching and mismatched release tags, tag-only and branch-only pushes, a version decrease, and a stale lockfile.
