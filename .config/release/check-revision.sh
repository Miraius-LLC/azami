#!/bin/sh
set -eu
expected=${EXPECTED_COMMIT:-${GITHUB_SHA:?}}
case "$expected" in *[!0123456789abcdef]*) exit 1 ;; esac
test "${#expected}" -eq 40
test "$GITHUB_SHA" = "$expected"
test "$(git rev-parse HEAD)" = "$expected"
printf 'Verified checkout: %s\n' "$expected"
