#!/usr/bin/env bash
set -euo pipefail
commit=${1:?release commit}
[[ "$commit" =~ ^[0-9a-f]{40}$ ]]
jq -e --arg commit "$commit" '
  .head_sha == $commit and .conclusion == "success" and .status == "completed" and
  .event == "workflow_dispatch" and .path == ".github/workflows/platform-check.yml"
' "${2:?saved workflow run JSON}" >/dev/null
