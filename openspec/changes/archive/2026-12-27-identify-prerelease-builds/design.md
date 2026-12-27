# Design

## Context

See proposal.md for motivation. This is a source inspection, not an executed release rehearsal.

- `Cargo.toml:27` declares 0.0.2; CLI clap derives its version (`apps/cli/src/lib.rs:44`). No build commit is supplied today.
- `apps/server/src/lib.rs:575` logs Server listening with addresses, without build identity. Worker connection reporting runs through `apps/worker/src/connection.rs:326` and the launcher in `apps/azami/src/main.rs`.
- `apps/cli/src/formation.rs:504` reads Run status. That is Run state, not live process identity. `apps/server/src/run_commands.rs:214` records package version at Run creation and preserves it on retries; it cannot identify a subsequently restarted server.
- Protocol versions are integers negotiated by `packages/client/src/lib.rs:2000`; product versions do not participate. Storage compatibility in `packages/storage/src/compatibility.rs` is separately versioned.
- `apps/azami/Dockerfile` copies source directories without Git. Homebrew installs prebuilt archives, not a source build; Git must not be needed at installation or runtime.

## Goals / Non-Goals

**Goals:** Attribute daily-use observations to an immutable build; retain stable channel behavior; extend existing checks with limited fixtures.

**Non-Goals:** Remote version inventory, new RPCs, health endpoints, Ledger migrations, runtime Git queries, automatic upgrading, or binary replacement/rollback procedures.

## Decisions

### Stage boundary

Only Stage 1 is required to complete and archive this change: development
version, local build identity, startup logs, and the publication guard.
Stage 2 must be proposed separately; RC, Docker metadata propagation and
latest checks cannot block daily use or closure of Stage 1.

### Stage 1 publication guard

Place a required validation step immediately after checkout in the release
workflow's plan job, before `dist host --steps=create` (currently line 80),
not merely before `gh release create` (line 289). On publishing/tag runs,
reject a dev tag or dev workspace version, unsupported tags (including RC
until Stage 2), disagreement between the destination tag and workspace
version, and any workspace package lock mismatch or missing entry. Fail
closed on parse/read failure. All publishing jobs must depend on successful
validation; PR-only nonpublishing `dist plan` may inspect a dev checkout.
The local pre-push hook is supplemental, never the sole enforcement point.
The pinned cargo-dist has no pre-plan hook. Use the repository generation
overlay in `cargo xtask release-workflow --write` after upstream CI generation; its
tracked guard step must precede dist installation and host creation.
Set cargo-dist `allow-dirty = ["ci"]` so internal plan/build generation
checks accept the intentional overlay. The xtask generates from a temporary
source snapshot with that setting removed only in the snapshot. The default
check compares the full generated YAML plus both overlay steps without
writing the checkout; successful --write atomically replaces only the
workflow. The second overlay step runs this full check after dist installation
and before host creation, on both PR and publishing paths. Normal CI also
runs the full comparison with pinned dist. Workspace tests require both
steps, their ordering, the CI invocation and the scoped setting. Verify
changed-action rejection and interruption safety without publishing.

### Version lifecycle

Use SemVer package versions: 0.0.3-dev during development, 0.0.3-rc.1 (then rc.2, etc.) for candidates, and 0.0.3 for stable. Commit matching root manifest and all workspace lock entries together. Do not create daily dev tags. Candidate tags identify immutable reviewed commits. Immediately after stable publication, before subsequent feature work, commit 0.0.4-dev on develop. Never move the release tag. The release guide must describe this separately from its current stable publication recipe; do not assume the external release resolver accepts RC numbers without verifying it.

### Build-time identity, not runtime discovery

Use one build identity value for CLI display and process startup logging. Prefer a small build helper at the CLI/binary boundary over a cross-workspace metadata framework. Proposed prerelease display:

```text
azami 0.0.3-dev (commit 0123456789abcdef0123456789abcdef01234567; source dirty)
azami 0.0.3-rc.1 (commit 0123456789abcdef0123456789abcdef01234567; source clean)
azami 0.0.3
```

The SHA above is an illustrative placeholder, not a tested candidate.

Source states are `clean`, `dirty`, and `unknown`. Stable `--version` stays exactly `azami 0.0.3` plus newline, though stable startup logs may include metadata. Do not append this display string to persisted Run version fields or wire fields.

Resolve explicit inputs as a pair (`AZAMI_BUILD_COMMIT`,
`AZAMI_BUILD_SOURCE_STATE`). A complete valid pair supplies the identity;
a partial pair never borrows its missing half from Git. Malformed explicit
values produce an actionable build diagnostic; missing or unverifiable
information produces unknown, never inferred clean.

| Build input or transition | Embedded commit | Embedded source state | Refresh behavior |
| --- | --- | --- | --- |
| Checkout with clean build inputs | Full HEAD SHA | clean after successful status inspection | Update generated identity only if tuple changes |
| Linked worktree | That worktree's HEAD, not another checkout's | Its own build-input staged/unstaged/nonignored untracked state | Resolve Git paths through Git; support detached HEAD |
| Commit-only change, unchanged source state | New HEAD SHA | Observed state | Regenerate once for changed tuple |
| Build inputs clean to dirty or dirty to clean | Current HEAD SHA | New observed state | Regenerate once; ignored output does not count |
| Dirty content changes while tuple stays dirty/same HEAD | Same HEAD SHA | dirty | No metadata rewrite; input-triggered compilation is allowed |
| Documentation-only edits | Same HEAD SHA | Unchanged | Build remains fresh |
| Git-free build, neither override | unknown | unknown | Build succeeds; unchanged unknown tuple does not rewrite |
| Complete valid override pair | Supplied SHA | Supplied clean/dirty/unknown | Change only when pair changes; supplied values are provenance assertions, not local verification |
| Commit override only | Valid supplied SHA | unknown | Build succeeds without consulting Git for the missing state |
| State override only | unknown | unknown | Build succeeds; a lone clean assertion is insufficient |
| HEAD known but status inspection fails | Known HEAD SHA | unknown | Never label clean on inspection failure |
| Git unavailable or HEAD cannot be resolved | unknown | unknown | Build succeeds |

Watch concrete existing paths with Cargo rerun-if-changed: Git index,
HEAD, logs/HEAD, current branch ref and packed-refs resolved by git rev-parse
--git-path, the linked worktree `.git` file, plus build input directories/files.
Do not emit an always-missing sentinel. Use git --no-optional-locks for
discovery so it does not rewrite the index while inspecting source state.
The input set is apps, packages, domain, plugins, locales, xtask,
Cargo.toml, Cargo.lock, rust-toolchain.toml, .cargo and .config/clippy.toml.
Dirty means changes (including nonignored untracked files) in this input
set, not documentation or other repository files. Index changes may trigger
rediscovery even when that tuple remains unchanged; unchanged builds stay
fresh. Index-only removal/restoration and linked `.git` removal must each
refresh without touching any source file.

Resolve the source root at build-script execution, and also use compile-time
`env!("CARGO_MANIFEST_DIR")` in the helper's build-script watch. Cargo tracks
that environment dependency when deciding whether the library build script
can be reused across source checkouts. A library-and-binary fixture verifies
A/B/A builds sharing one target and compares each checkout's full commit.
A binary-only build-script fixture missed the original failure and is not
sufficient regression coverage.

Cargo's normal mtime-based detection applies: restoring timestamps or
concurrent edits during a build is outside this identity guarantee. The
index watch passed repeated unchanged-build freshness assertions with
`--no-optional-locks`; it did not cause the hypothesized rebuild on every
invocation, so no latency comparison was needed or performed. These are
incremental correctness checks, not build-speed measurements. The earlier
missing-sentinel attempt rebuilt on every invocation and was rejected.

Docker-specific input propagation and official RC metadata are Stage 2.
Stage 1 already compiles without Git using the fallback above. Homebrew
extracts a prebuilt binary and does not need Git at runtime.

### Running server and Worker: startup logs

Emit a structured startup record on standard error from the actual long-running server/Worker path, after logging setup, containing role, PID, an explicit UTC startup timestamp as Unix epoch milliseconds, package version, commit, and source state. The timestamp is captured at process startup, never compiled into build identity. Identify the process by role, PID and startup time; no new connection metadata is required. Do not emit server-start records from readiness/migration commands or Worker-start records from pairing/join. The identity record is independent of tracing filters and contains no operational configuration.

Document retained stderr/service logs and container logs as the smallest method. For a process whose stderr was saved as `server.log` or `worker.log`, inspect that existing log and match role/PID/start time; for a container use its existing logs. Neither `azami --version` in another process nor `docker exec ... azami --version` proves the running process version after a binary replacement. If the matching startup record is missing, report the running build as unknown; promise no recovery beyond retained logs and never restart to obtain it. Document `rg "build_identity" server.log worker.log` for saved stderr and the service manager’s journal or `docker logs <container>` for existing managed logs, matching role, PID and startup timestamp. Use `build_identity` as the record marker. A new status RPC would solve remote discovery but is unnecessary for this scope.

### Stage 2 reference: observed RC workflow behavior and proposed policy

These rows describe the inspected baseline, not Stage 1 (whose guard rejects RC until Stage 2). All rows assume a matching committed RC version and successful jobs. Conditions are read from the checked-in workflows, not from a dispatched run.

| Entry point | Current behavior for v0.0.3-rc.1 | Stable-channel action |
| --- | --- | --- |
| release.yml:44 tag push | Glob accepts suffixes; dist host/build creates platform archives, checksums and attestations. Lines 281–289 use the manifest's prerelease flag when creating the GitHub Release. | Assert RC plan says prerelease; explicitly prevent latest promotion in generated workflow/configuration and test it. Keep generation reproducible. |
| release.yml:295 Homebrew call | Called only for non-prereleases or when plan.publish_prereleases permits it. Cargo.toml does not explicitly enable prerelease publishing. | Keep stable-only gate; do not rely on this outer gate alone. |
| homebrew-bump.yml stable-tag step | Even if called, stable regex rejects rc and exits successfully without tag output; all mutating steps require that output. Also checks plan and GitHub Release are not prerelease. | Preserve this defense and numeric stable-only comparison. No RC formula or normal brew upgrade delivery. |
| server-image-check.yml tag push | `v[0-9]*.[0-9]*.[0-9]*` is a glob and matches rc; syntax regex explicitly accepts suffixes. Exact v + workspace version must match. Builds/smokes locally, no registry push. | Retain RC checks; pass build identity into Docker. |
| server-image-publish.yml | No tag-push trigger. Manual dispatch on default branch calls check with selected tag. Push also requires publish=true, first attempt, enable variable, protected environment and approval history. | Explicitly selected RC is allowed under same approval. Push only `:$RELEASE_TAG`; current workflow never writes latest. |
| deploy/compose.yaml and versioned archives | Installation selects a version/digest or release asset. No workflow here auto-upgrades an existing process. | Document RC opt-in; preserve stable installation examples. |

No inspected ordinary Homebrew or image path automatically delivers RC. GitHub RC assets are intentionally public/opt-in; the release workflow currently derives prerelease classification from dist rather than independently checking it and does not explicitly pass a latest guard. Add explicit RC prerelease/not-latest assertions, not a new distribution channel. Do not execute any publication as part of drafting.

### Version-sensitive inventory

| Location | Effect of -dev / RC | Proposed treatment |
| --- | --- | --- |
| Cargo.toml:27 and Cargo.lock workspace entries | Cargo SemVer can represent prereleases; mismatched files break locked build/version equality. | Bump all workspace entries together; do not edit dependency versions. |
| xtask/src/release_version.rs:141 | Stable three-integer parser rejects suffixes. `check(..., false)` silently skips RC/dev; strict check errors. | Stage 1 adds mandatory stable publication validation and dev rejection; Stage 2 may extend RC equality parsing. Preserve stable-only comparison. |
| xtask/src/release_version.rs:86,129 | Plugin baseline and Homebrew ordering depend on stable parser and numeric tuple. | Keep stable-only: simply broadening shared parser would incorrectly change these policies. |
| xtask/tests/release_version_guard.rs:103,207 | Existing guards test stable tags and intentionally exclude RC from Homebrew. | Add dev rejection and stable mismatch fixtures now; defer RC acceptance fixtures to Stage 2 and retain Homebrew RC skip tests. |
| apps/cli/src/lib.rs:44; apps/azami/tests/cli_smoke.rs:614 | Bare package version today; existing smoke assertion uses contains(package version), so suffix display alone does not break it. | Add exact stable and prerelease identity assertions; preserve help/version under malformed config. |
| homebrew-bump.yml formula test | Exact `azami #{version}` assertion. | Stable output unchanged; never feed RC into this stable formula. |
| apps/server/src/run_commands.rs:214; domain/formation/src/run.rs:21 | Product version is an opaque string retained with start facts. No three-number parser found here. | Keep package version string, retain retry behavior; no build metadata in Ledger. |
| packages/client/src/lib.rs:2000; storage compatibility | Integer wire/schema/event generations, not product SemVer. | No changes or inferred compatibility promises. |
| server-image-check.yml tag regex/equality | RC already accepted, but mismatched manifest fails. | Keep exact equality; verify metadata label/binary consistency. |
| Cargo.toml dist 0.33.0; .config/develop-tools.json release versionFiles | Dist supports prerelease path in checked-in workflow; external resolver implementation is not in this checkout. | Inspect pinned resolver's supported RC input before documenting executable release commands; no publication trial. Tool version 0.6.32 is not Azami's version and must not be bumped. |
| docs/release.md stable examples/record paths | Examples assume vX.Y.Z and a stable release flow, not an executable RC recipe. | Add channel/lifecycle examples and RC record naming; preserve historical release records. |

Hard-coded 0.0.2 values in server/formation test start facts are historical fixture strings, not version-order checks; preserve those fixtures. The inventory establishes an RC guard gap and required new assertions, not a claim that all current builds fail solely from adding -dev.

## Risks / Trade-offs

- Lost startup logs prevent exact running-process identification → state retention requirement and unknown cases; defer remote inventory.
- Git worktree/build caching can produce misleading metadata → exercise HEAD-only, dirty-only and untracked-only rebuilds and Git-free compilation.
- Generated release workflow edits can drift → change the owning cargo-dist configuration/customization and verify generated output.
- Broadening a single parser could expose prereleases to stable channels → separate equality guard from stable policy, with negative cases.
- External release resolver RC behavior is unverified → inspect its pinned implementation/help before documenting commands; do not dispatch checks or tags to discover behavior.

## Migration Plan

Land Stage 1's four behaviors with their focused tests and documentation.
The change can close after those pass, without RC or Docker work. Existing
Ledger/protocol data is unchanged. Record daily-use evidence with local
version and retained startup identities. Track RC preparation, Docker input
propagation, latest checks and resolver RC verification in a separate Stage 2
change before enabling candidate publication. Binary replacement and rollback
remain outside this change.
