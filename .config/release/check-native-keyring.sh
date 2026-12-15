#!/bin/sh
set -eu

if [ "${GITHUB_ACTIONS:-}" != true ] ||
   [ "${RUNNER_ENVIRONMENT:-}" != github-hosted ] ||
   [ "${RUNNER_OS:-}" != macOS ]; then
    exit 0
fi

read_default_keychain() {
    output=$(security default-keychain -d user 2>/dev/null) || return 1
    printf '%s\n' "$output" | awk '
        NR == 1 && /^[[:space:]]*"\/[^"]+"[[:space:]]*$/ {
            sub(/^[[:space:]]*"/, "")
            sub(/"[[:space:]]*$/, "")
            path = $0
        }
        END {
            if (NR != 1 || path == "") exit 1
            print path
        }
    '
}

# The native adapter uses the user domain's default keychain.
if ! original_keychain=$(read_default_keychain) || [ ! -f "$original_keychain" ]; then
    printf '%s\n' 'Could not record the original default Keychain. No switch was attempted.' >&2
    exit 1
fi

keychain_dir=$(mktemp -d "${RUNNER_TEMP:?}/azami-keyring.XXXXXX")
keychain="$keychain_dir/fixture.keychain-db"
switch_started=false
test_pid=

cleanup() {
    test_exit=$?
    trap - EXIT
    trap '' INT TERM
    if [ "$switch_started" = true ]; then
        if ! security default-keychain -d user -s "$original_keychain" ||
           ! restored_keychain=$(read_default_keychain) ||
           [ "$restored_keychain" != "$original_keychain" ]; then
            printf '%s\n' 'Could not restore and verify the original default Keychain.' >&2
            exit 1
        fi
    fi
    if [ -f "$keychain" ]; then
        security delete-keychain "$keychain"
    fi
    rmdir "$keychain_dir"
    exit "$test_exit"
}

interrupt() {
    trap '' INT TERM
    if [ -n "$test_pid" ]; then
        kill -TERM "$test_pid" 2>/dev/null || :
        wait "$test_pid" || :
    fi
    exit "$1"
}

trap cleanup EXIT
trap 'interrupt 130' INT
trap 'interrupt 143' TERM

security create-keychain -p azami-ci-fixture "$keychain"
security unlock-keychain -p azami-ci-fixture "$keychain"
switch_started=true
security default-keychain -d user -s "$keychain"
AZAMI_TEST_DISPOSABLE_KEYRING=keyring AZAMI_TEST_KEYRING_PATH="$keychain" \
    cargo test --locked -p azami-config --test credentials \
    -- disposable_native_credential_round_trip --ignored --exact &
test_pid=$!
test_exit=0
wait "$test_pid" || test_exit=$?
test_pid=
exit "$test_exit"
