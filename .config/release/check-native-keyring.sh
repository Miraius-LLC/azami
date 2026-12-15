#!/bin/sh
set -eu

if [ "${GITHUB_ACTIONS:-}" != true ] ||
   [ "${RUNNER_ENVIRONMENT:-}" != github-hosted ] ||
   [ "${RUNNER_OS:-}" != macOS ]; then
    exit 0
fi

# The native adapter uses the user domain's default keychain.
original_keychain=$(security default-keychain -d user 2>/dev/null || true)
original_keychain=$(printf '%s\n' "$original_keychain" | sed -n 's/^[[:space:]]*"\(.*\)"[[:space:]]*$/\1/p')
keychain_dir=$(mktemp -d "${RUNNER_TEMP:?}/azami-keyring.XXXXXX")
keychain="$keychain_dir/fixture.keychain-db"
cleanup() {
    if [ -n "$original_keychain" ]; then
        security default-keychain -d user -s "$original_keychain"
    fi
    security delete-keychain "$keychain"
    rmdir "$keychain_dir"
}
trap cleanup EXIT

security create-keychain -p azami-ci-fixture "$keychain"
security unlock-keychain -p azami-ci-fixture "$keychain"
security default-keychain -d user -s "$keychain"
AZAMI_TEST_DISPOSABLE_KEYRING=keyring cargo test --locked -p azami-config --test credentials \
    -- disposable_native_credential_round_trip --ignored --exact
