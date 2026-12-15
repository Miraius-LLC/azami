# Design

## Context

At `2d8c30dd`, `packages/config/Cargo.toml` selects keyring 3.6.3 with
`apple-native` on macOS and `sync-secret-service, crypto-rust, vendored`
on Linux. `packages/config/src/credentials.rs` owns the adapter, the
canonical origin and scope, and the protected file. Explicit Client stdin
and `AZAMI_TOKEN` precede interactive saved credentials. The Worker always
uses the protected file with the selected origin, including from a managed
service. `worker pairing` and `worker revoke` read the Operator token from
stdin. The shipped `worker join` saves a Worker credential. No current CLI
command enrolls a Client into the keyring, so acceptance of that generic
storage path uses the existing config API.

## Goals / Non-Goals

Use keyring 4 for saved Clients and make local storage and Worker enrollment
failures actionable. The public cutover uses a different origin and fresh
credentials. Keep the old deployment's keychain items, protected files,
and Node registrations for rollback. Leave import, copying, automatic
re-enrollment, backend selection flags, and new Client enrollment commands
out of this change.

## Decisions

### Upstream change and selection

| Area | keyring 3.6.3 in Azami | keyring 4.2.0 `v1` |
| --- | --- | --- |
| API | Built-in target store selected by Cargo features. `Entry::new`, `get_password`, and `set_password` wrap it. | The `v1` wrapper, restored in 4.1, keeps these calls and uses `keyring-core` underneath. Its lazy initializer chooses one native store per process. Construction can return `NoDefaultStore` when initialization fails. Use the maintained wrapper without initializing a second global store. Core on its own needs an explicit store. [Release notes][releases], [wrapper source][v1], [core docs][core]. |
| macOS | Apple native generic password in the login Keychain, keyed by service and account. | `apple-native-keyring-store/keychain` uses the login Keychain and generic passwords. Keep this selection for the standalone CLI. The separate data-protection backend has different access and signing requirements. [3.6.3 source][old-mac], [Apple store API][mac-store], [Apple TN3137][apple]. |
| Linux desktop | D-Bus Secret Service through the synchronous libdbus adapter. New items use the default collection. | The wrapper uses the zbus provider with the Rust crypto feature. Its initialization opens an encrypted Secret Service session and new items use the default collection. Lookup without a target searches by service and username across collections, so a previous item for those identifiers can be visible. [3.6.3 source][old-ss], [4.2.0 manifest][manifest], [provider docs][zbus], [provider source][zbus-source]. |
| Linux without desktop | Azami's session-bus check and protected file fallback support machines without a reachable Secret Service. | Keep the check and fallback. A running session bus can lack an accessible Secret Service or default collection. The optional kernel keyutils provider works without Secret Service but its keys are in memory and vanish on reboot. Leave it out of the dependency graph. [Secret Service specification][ss], [keyutils persistence][keyutils]. |

Use `keyring = "4.2.0"` with explicit `v1` and default features disabled
on the existing two targets. Keep the resolved versions in Cargo.lock.
The wrapper declares Rust 1.88. Verify the complete resolved dependency
graph with the workspace toolchain on both targets. Keep the service
`azami` and the account containing scope and canonical origin. The
public cutover uses a different canonical origin. Compare the effective
old and new scheme, host and port before first using credentials against
the replacement. If both origins normalize to the same value, stop the
cutover and select a distinct origin. Matching service and account would
otherwise select, and on a save replace, the same native item. A
development replacement that intentionally keeps the same deployment and
origin continues ordinary credential lookup. Add no scanning, copying or
deleting old items.

### Operator cutover

After verifying the new Server and its distinct origin, obtain its new
Operator token through the existing protected provisioning procedure.
Update the old `AZAMI_TOKEN` value or the protected input source for commands
that read the token from stdin. Before running the first Operator command,
use `azami config explain` in the actual terminal or launcher configuration
to check the effective origin and the credential source it can resolve.
For pairing and revoke, check the selected stdin source separately because
the configuration explanation never consumes it. Confirm the new token
with an authenticated read on the intended Server, then pair and join
Workers with fresh inputs. Worker join never provisions a Client token.

### Failure handling

Keep the environment guard ahead of the Linux backend call. The wrapper's
`store_status` describes one initialization attempt for the process. A
successful status does not prove access to a collection. Treat missing or
unavailable native storage as the existing fallback case. Preserve the
distinction between a missing entry (`NoEntry` on read) and a backend
failure. The zbus provider uses `NoStorageAccess` for locked, no-result,
and prompt failures, and `PlatformFailure` also wraps credential write
errors. Use the operation stage and typed error to decide whether a write
could have happened. A known pre-write inability to use the store may
fall back to the protected file. A write whose result is unknown must
report failure without saving another copy. Ambiguity and malformed
stored values require correction. Do not expose native error bodies,
raw metadata, tokens, or paths in logs. [Provider error and operation
source][zbus-source].

On a headless Linux host, the same account and its absolute
`XDG_DATA_HOME` or `HOME/.local/share` must be available to the process.
The existing owner-only directory and atomic credential file remain
`azami/credentials` beneath that data location. A service without a
usable home or secure directory must fail with a safe instruction to
check that account's HOME, XDG settings and ownership. No desktop or
keyutils setup is required for the Worker. For an interactive headless
Client, `azami config explain` can identify an existing protected file as
`protected_file`. If there is no entry, supply the new Server's explicit
Client token via `AZAMI_TOKEN` or the documented stdin path of the command
that accepts it. Neither explaining configuration nor using an explicit
token saves an entry. Keep the existing noninteractive input rules.

At startup, distinguish no local Worker enrollment for the selected
origin from a definitive remote rejection of a loaded Worker credential.
For a local miss, point to `azami worker join --help` and ask for fresh
pairing from the intended server. For a definitive rejection, preserve the
authentication classification and the existing terminal connection
behavior. Render the following in English and equivalent Japanese,
including in the Worker service's startup diagnostics.

> The server rejected this Worker's saved credential. If you are switching
> deployments, finish the server cutover and check the configured server
> in the Worker service's environment. For the intended server, ask the
> Operator for fresh pairing input, then run azami worker join SERVER.
> See azami worker join --help before replacing an existing enrollment.

The program cannot infer a credential's age from the protected file or
from an authentication rejection. Use the recovery hint for a revoked
credential as well. Preserve the existing interactive replacement
confirmation or explicit `--replace` requirement. A network interruption keeps the existing reconnect
policy. On a confirmed enrollment with a local save failure, retain the
existing recovery rules for the issued Node and consumed input.

### Implementation estimate

| Files | Approximate change |
| --- | ---: |
| `packages/config/Cargo.toml`, `packages/config/src/credentials.rs` | 5–10 manifest lines and 20–45 adapter lines |
| `apps/azami/src/main.rs`, `apps/azami/src/worker_service.rs` if its preflight needs the same mapping, `apps/cli/src/failure.rs`, `locales/{en,ja}.ftl` | 35–75 lines across typed diagnostics and translations |
| `packages/config/tests/credentials.rs`, `apps/azami/tests/cli_smoke.rs` and the existing Worker service fixture if needed | 90–180 test lines |
| `docs/configuration.md`, `docs/operations/upgrade-v0-0-3.md`, `docs/release/v0-0-3.md`, `docs/adr/0005-storage-and-speed.md` | 20–40 documentation lines |
| `Cargo.lock`, `THIRD-PARTY-NOTICES.txt` | Generated from the resolved dependency graph |

## Risks / Trade-offs

The Linux provider changes from libdbus to zbus. A missing session, a
connected bus without the service, and an available but locked collection
are distinct test conditions. Exercise the real adapter from the normal
CLI/runtime context to catch blocking or unexpected prompts. Keep the
new and old deployments isolated with separate origins and test with
disposable users, keyrings, files, and servers. An isolated HOME alone
does not isolate the macOS login Keychain. The acceptance tasks record
platform results separately.

[releases]: https://github.com/open-source-cooperative/keyring-rs/releases
[v1]: https://github.com/open-source-cooperative/keyring-rs/blob/v4.2.0/src/v1.rs
[manifest]: https://github.com/open-source-cooperative/keyring-rs/blob/v4.2.0/Cargo.toml
[core]: https://docs.rs/keyring-core/1.1.0/keyring_core/
[old-mac]: https://github.com/open-source-cooperative/keyring-rs/blob/v3.6.3/src/macos.rs
[old-ss]: https://github.com/open-source-cooperative/keyring-rs/blob/v3.6.3/src/secret_service.rs
[mac-store]: https://docs.rs/apple-native-keyring-store/1.0.3/apple_native_keyring_store/keychain/struct.Store.html
[apple]: https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains
[zbus]: https://docs.rs/zbus-secret-service-keyring-store/1.0.1/zbus_secret_service_keyring_store/
[zbus-source]: https://docs.rs/crate/zbus-secret-service-keyring-store/1.0.1/source/src/
[ss]: https://specifications.freedesktop.org/secret-service/latest/
[keyutils]: https://docs.rs/linux-keyutils-keyring-store/1.0.0/linux_keyutils_keyring_store/#persistence
