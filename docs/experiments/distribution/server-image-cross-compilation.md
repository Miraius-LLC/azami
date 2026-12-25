+++
[[trials]]
date = "2026-12-25"
topic = "distribution"
trial_kind = "wall"
title = "Build a Linux amd64 Server image with a native Rust compiler"
status = "On hold"
reason = "The cross-built image passed a PostgreSQL 19 registry probe. The native build and the existing approval smoke check still need verification."
anchor = "decision"
revisit_when = "Run the Dockerfile and current image checks on native Linux amd64, and repeat paired builds under matched cache and load before making a general speed claim."

[[trials]]
date = "2026-12-25"
topic = "distribution"
trial_kind = "wall"
title = "First native Rust compiler image build attempt"
status = "Stopped"
reason = "APT rejected the misspelled Debian cross-compiler package name."
anchor = "first-attempt"
revisit_when = "Use Debian's package name and rerun the same Buildx command on the same profile."
+++

# Native Rust compilation for the Linux amd64 Server image

## Preregistration

Use one historical emulated build and one cross-build of the same Server
sources. Run the compiler on the Linux arm64 builder and target Linux amd64.
Use the same Apple silicon host and isolated 2-vCPU, 8-GiB Colima profile.
Record slot wait separately from build time and compare the timed Dockerfile
release step where available. Keep the documented Linux amd64 build invocation.
Stop if cross support requires substantially more than 15 additional lines.
Require matching platform, revision, runtime identity and version. Run the
existing image checks and exercise readiness and a write/read against a new
PostgreSQL 19 database before treating the output as usable. One sample per
variant can justify a follow-up trial. A/A variation is not measured.

## Conditions

Target: `apps/azami/Dockerfile:2`. Baseline:
`ba780910a73618ce9ffa2815ab4d170e13f9513f`. Candidate source:
`7144d8e666a19b3876d70daa637eb7504a4a07d9`. Both build invocations used
Buildx with `--platform linux/amd64 --load`, the same Dockerfile path and
the repository root as context. The candidate passes its exact revision
and `source clean` as build arguments. The dedicated profile has an arm64 guest.
The shared queue controls admission. Host load and Docker layer caches can vary.

## Results

### First attempt

Commit `f9523011c4352eea91932bc72a3c0e9c9112ec87` entered the slot after
0 seconds and failed in 4 seconds (Buildx exit 1, APT exit 100).
The arm64 builder started, but `gcc-x86_64-linux-gnu` was not a Debian package.
The toolchain executable uses an underscore and the package uses hyphens.
No image was produced. The candidate above corrects the name.

### Completed build

| Build | Queue wait (s) | Buildx wall time (s) | Dockerfile release step (s) | Whole slot (s) |
| --- | ---: | ---: | ---: | ---: |
| Emulated amd64 baseline | 829 | Not separately timed | 3,722.0 | 3,743 |
| Native arm64 to amd64 candidate | 0 | 243 | 239.8 | 264 |

The baseline slot includes image export and a successful verification. The
candidate slot did not export an archive and stopped early in the smoke test,
so the slot times cover different work. The closest timed steps are the
Dockerfile release steps. For these two observations the release-step ratio
was 15.5 with no A/A data. Both release steps executed. The candidate reused
the runtime package layer. The result is specific to this build host and
does not establish a speedup on Linux x86-64.

Buildx and the image checks exited 0. The inspected image was `linux/amd64`,
configured and effective UID:GID `10001:10001`, revision
`7144d8e666a19b3876d70daa637eb7504a4a07d9`, with image ID
`sha256:1cc7b26544692989ac3457cccd45589a159aa01c887805f15e6bd2cf0cdbe569`.
The binary reported Azami `0.0.3-dev`, the same commit and `source clean`.
The Dockerfile check and the workflow Compose assertions both exited 0.
The unmodified smoke assertions exited 1 because the workflow searched for
older wording after the Server correctly rejected a retired credential
variable. With the expectation updated in the local harness, the Server
reported Ready against PostgreSQL 19.0 and the HTTP authentication
assertions passed. The existing full enrollment smoke still exited 1
because the interactive approver reported `enrollment_terminal_required`.

An independent check of the same image used a fresh PostgreSQL 19.0 Ledger.
The Server reported Ready. A public Node registration request wrote an
entry to the Ledger. The local administration CLI read exactly that one
request, cancelled it, and read an empty registry. The probe and shutdown
exited 0. The same-architecture shell branch selected the original Cargo
command and output with stubbed commands. A native amd64 image build was
not run.

### Original evidence digests

| Original | SHA-256 |
| --- | --- |
| Emulated baseline log | `dbdf24aa27ed1a6ab346e711d426b05ee1fceafc9fc82206ac413f3aa7e43b64` |
| First cross-build log | `03670501754b39cf276defdfd1276ce2b2fb753f3d211dfe2f8c5863798bab9c` |
| Completed cross-build and original smoke log | `cef84c8e62121a30771d9a358dc1b0742b97048f683b44bdf1a285df1647cacd` |
| Approval smoke diagnostic run | `917837f16f4dffe50cba572d44517d93b384f712043995169bc2bf31f66c04de` |
| Completed registry probe log | `7983b7480303c67acc5c55dcf914706d0cea7a7100b2e3cc29b92d85bcbea4d6` |
| Local registry probe diff | `59b06f3b2fcd2eac2720aec81f81bab4e434427fa558b5a74b90933b1f7c412d` |

## Decision

Keep the Dockerfile change as a candidate. The measured build shows a
shorter release step on this arm64 host and a usable amd64 image in the
registry probe. The existing approval smoke and the native amd64 build
remain open verification items before adopting the change.

## Revisit conditions

Repeat the original command and compare build-step wall time under matched
cache and load, with A/A samples before using the difference as a performance
claim. Require the existing image checks on the native x86-64 build path before
shipping the Dockerfile change.
