+++
date = "2026-12-07"
area = "Release"
title = "Remove per-entry changelog markers"
status = "Adopted"
experiment = "Omit per-entry markers for releases that generate changelog sections from Git history."
result = "Commit `dbbe09c` documents Git-log changelog generation with stamping disabled. Commit `f8db144` adds the v0.0.2 Unreleased entries without per-entry markers. Maintenance cost was not measured."
reason = "Git history supplies the dated release subsection. The `f8db144` snapshot still contains status markers in the curated v0.0.1 baseline. Removing those legacy markers for public presentation is a separate changelog cleanup that preserves the release entries and their evidence."
+++
