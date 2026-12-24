#!/bin/sh
set -eu
local_setup=false
if [ "${1-}" = --platform-setup ] && [ "${GITHUB_ACTIONS-}" != true ]; then
    local_setup=true
    expected=$(git rev-parse HEAD)
else
    expected=${EXPECTED_COMMIT:?expected release commit}
fi
case "$expected" in *[!0123456789abcdef]*) exit 1 ;; esac
test "${#expected}" -eq 40
if [ "$local_setup" = false ]; then
    test "$GITHUB_SHA" = "$expected"
fi
test "$(git rev-parse HEAD)" = "$expected"
printf 'Verified checkout: %s\n' "$expected"
