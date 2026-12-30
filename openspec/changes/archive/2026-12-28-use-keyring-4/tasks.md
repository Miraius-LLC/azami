# Tasks

> Consolidated into [use-code-enrollment-only](../2026-12-30-use-code-enrollment-only/tasks.md) on 2026-12-28.

## 1. Dependency and diagnostics

- [x] 1.1 Update the config adapter and lockfile to keyring 4. Check target features and licenses, regenerate third-party notices, and verify no legacy keyring or optional keyutils backend is built.
- [x] 1.2 Preserve credential precedence and protected-file permissions. Add typed tests for absent storage, no entry, ambiguous entries, and a native write with an unknown result. Check that fallback and failures cannot expose secrets.
- [x] 1.3 Give foreground and managed Worker startup the same missing-enrollment and remote-rejection guidance in English, Japanese and JSON. Keep the existing save-failure and reconnect behavior.

## 2. Acceptance

- [ ] 2.1 In a disposable macOS login Keychain and a disposable Linux desktop session, save a synthetic Client through the config adapter and read it from a new process without an explicit token. Seed the old origin first and verify the new origin misses until saved and the old entry remains intact. Exercise a locked store without changing the daily user's keychain or prompts.
- [x] 2.2 On Linux, check both a session with no bus and a bus without Secret Service. Verify Client file fallback, modes 0700/0600, and readback from a new process. Run Worker join and managed restart without a desktop or inherited token. Verify the enrolled Node connects and stays the same across restart and, in the disposable VM, reboot followed by login.
- [ ] 2.3 Rehearse fresh-origin cutover with an existing enrollment on macOS and Linux; use the installed Worker lifecycle check in [code enrollment](../2026-12-30-use-code-enrollment-only/tasks.md#consolidated-acceptance) for same-Node continuity. Check the pre-join diagnostic, the definitive rejection of a stale credential at the intended origin, successful fresh pairing, and preservation of the old deployment state. Verify a transient connection failure follows normal retry and reject unsafe credential files.
- [x] 2.4 Update configuration and cutover documentation, dependency baseline and release record. Exercise two effective origins, explicit Client token replacement and the authorized read before Worker pairing. Record actual macOS and Linux results separately. Run the workspace check and verify generated notices.

See the [acceptance record](verification.md) for per-platform results.

On macOS, use the hosted [platform check](../../../../.github/workflows/platform-check.yml),
which runs `sh .config/release/check-native-keyring.sh` to create, verify and
restore the temporary Keychain. The fixture rejects direct local runs.

On a disposable Linux guest, set `AZAMI_TEST_DISPOSABLE_KEYRING=keyring` for
a Secret Service session or `protected_file` for a missing session bus or a
private bus without Secret Service. Run
`cargo test --locked -p azami-config --test credentials -- disposable_native_credential_round_trip --ignored --exact`.
