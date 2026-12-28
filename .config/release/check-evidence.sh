#!/bin/sh
set -eu
commit=${1:?release commit}
case "$commit" in *[!0123456789abcdef]*) exit 1 ;; esac
test "${#commit}" -eq 40
jq -e --arg commit "$commit" --slurpfile evidence "${3:?saved workflow jobs JSON}" '
  . as $run |
  .head_sha == $commit and .conclusion == "success" and .status == "completed" and
  .event == "workflow_dispatch" and .path == ".github/workflows/platform-check.yml" and
  (.id | type == "number") and (.run_attempt | type == "number") and
  ($evidence | length == 1) and
  ($evidence[0].jobs |
    ((map(.name) | sort) as $names |
      $names == ["Linux (PostgreSQL 19)", "Windows MSVC", "macOS"] or
      $names == ["Linux (PostgreSQL 19)", "Windows MSVC", "Windows candidate ZIP", "macOS"]) and
    all(.[]; .run_id == $run.id and .run_attempt == $run.run_attempt and
      .head_sha == $commit and .status == "completed" and
      (.conclusion == "success" or (.name == "Windows candidate ZIP" and .conclusion == "skipped"))))
' "${2:?saved workflow run JSON}" >/dev/null
