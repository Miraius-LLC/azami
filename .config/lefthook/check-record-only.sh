#!/bin/sh
set -eu

if [ "${1:-}" = --local ]; then
    status=$(git status --porcelain) || exit 1
    [ -z "$status" ] || exit 1
    branch=$(jq -er '.integrationBranch | select(type == "string" and length > 0)' .config/develop-tools.json) || exit 1
    ref="refs/heads/$branch"
    before=$(git rev-parse --verify "refs/remotes/origin/$branch^{commit}") || exit 1
    head=$(git rev-parse --verify HEAD) || exit 1
    printf '%s %s %s %s\n' "$ref" "$head" "$ref" "$before" |
        .config/develop-tools/resolve pre-push ci-change-scope --pre-push
else
    exec .config/develop-tools/resolve pre-push ci-change-scope --pre-push
fi >/dev/null 2>&1
