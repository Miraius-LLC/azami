#!/usr/bin/env bash
set -euo pipefail
expected=${EXPECTED_COMMIT:-${GITHUB_SHA:?}}
[[ "$expected" =~ ^[0-9a-f]{40}$ ]]
test "$GITHUB_SHA" = "$expected"
test "$(git rev-parse HEAD)" = "$expected"
printf 'Verified checkout: %s\n' "$expected"
