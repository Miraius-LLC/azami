#!/bin/sh
set -eu
commit=${1:?release commit}
case "$commit" in *[!0123456789abcdef]*) exit 1 ;; esac
test "${#commit}" -eq 40
jq -e --arg commit "$commit" '
  .head_sha == $commit and .conclusion == "success" and .status == "completed" and
  .event == "workflow_dispatch" and .path == ".github/workflows/platform-check.yml"
' "${2:?saved workflow run JSON}" >/dev/null
