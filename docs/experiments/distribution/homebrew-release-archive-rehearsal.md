+++
date = "2026-12-12"
topic = "distribution"
trial_kind = "wall"
title = "Homebrew release archive installation and upgrade timing baseline"
status = "On hold"
reason = "The isolated archive check recorded one install or upgrade per scenario from different prefix states."
anchor = "decision"
revisit_when = "Repeat the same archive versions and Homebrew commands with matched prefix and cache state, recording paired elapsed wall time."
+++

# Homebrew release archive rehearsal for v0.0.2

## Preregistration

Follow the [Homebrew rehearsal procedure](../../release.md#verify-homebrew-installation-and-upgrade)
with a local v0.0.2 version commit and the release archive build
for each supported target. Use cargo-dist 0.33.0 with
`dist build --tag v0.0.2 --artifacts=local --target <target>`. Inspect
the archives and verify their SHA-256 sidecars.

Render the [archive formula template](../../../.github/workflows/homebrew-bump.yml)
with the candidate version, local archive URLs, and their real checksums.
Use two independent Homebrew prefixes, caches, and home directories. Install
v0.0.2 in one. In the other, install the official v0.0.1 archive through the
same local tap, advance that tap to the candidate formula, then run
`brew upgrade`. Confirm the installed and linked versions and run the
formula's test against both v0.0.2 installations. Use a disposable SQLite
server and a separate Worker enrollment for each smoke check. Record
wall time for each Homebrew command as a single observation.

## Conditions

Both candidate archives came from the same version-only commit,
`2f7d42f373e830a95946d91e40f1c482b1193403`, based on
`642686ae393c22c3bbba8684f7f5fee20922c9e7`. The official v0.0.1 baseline
comes from `674f8398d9412a79681ad6b215f54618686cfae4`. The release workflow
and tap update were not dispatched.

Homebrew ran on arm64 macOS 27.2.1 (Apple M5 Pro, 18 logical CPUs) with
Homebrew 7.0.21. The host's load averages before the candidate install
and upgrade sequence were 0.61, 1.12, and 1.20 (one, five, and fifteen minutes). CPU affinity and colocated
activity were not recorded. Builds used the existing toolchain and
dependency caches. Each Homebrew prefix used its own cache.

The second archive was built on x86-64 Linux 7.3.6, in a KVM guest with
32 logical CPUs (AMD Ryzen 9 9955HX). Cargo was limited to six jobs and
was not pinned. Late in the build the Linux guest's load averages were
45.31, 50.56, and 41.89. No Homebrew command ran in this Linux build.

## Results

Both local candidate archives contained the Azami executable, `LICENSE`,
and `THIRD-PARTY-NOTICES.txt`. Their SHA-256 hashes matched the cargo-dist
sidecars. The extracted Linux executable reported `azami 0.0.2`.

| Candidate archive | SHA-256 |
| --- | --- |
| `azami-aarch64-apple-darwin.tar.xz` | `598275fe16b326374fea38da65d63d9c5553a862763d7fa9a3a1b1f0d4921a9d` |
| `azami-x86_64-unknown-linux-gnu.tar.xz` | `e6e800595e1245d0ad2da01b635a441bcf62191c0128a9eaf0a8d3a9fa33a860` |

The official v0.0.1 macOS archive used for the upgrade fixture had SHA-256
`7fc78ec20e6444bb21a85b1c74a741bc517bf1080148395c1eab9a459ee55dce`.

| Apple silicon scenario | Homebrew wall time | Version and smoke checks |
| --- | ---: | --- |
| Install the v0.0.1 baseline in the upgrade prefix | 1.856 s | Exit 0; Homebrew and the installed executable reported 0.0.1. |
| Fresh install of v0.0.2 | 1.891 s | Exit 0; Homebrew and the installed executable reported 0.0.2. The formula test, server readiness, Worker enrollment, and Worker connection passed. |
| Upgrade from v0.0.1 to v0.0.2 | 1.616 s | Exit 0; Homebrew listed 0.0.2 and the linked executable reported 0.0.2. The formula test, server readiness, Worker enrollment, and Worker connection passed. |

The formula's archive and checksum matched the staged files. The two smoke
checks used separate newly created SQLite Ledgers and tested the server and
Worker with the Homebrew-installed binaries. The first smoke harness stopped
at pairing because it did not keep the pairing output on a terminal. A retry
reached Worker enrollment but the Herdr socket path exceeded the Unix socket
length limit. The completed smoke checks used a dedicated pseudo-terminal for
pairing output and a short isolated Herdr runtime directory. The servers,
Workers, and Herdr test sessions were stopped afterward.

### Original evidence digests

| Original | SHA-256 |
| --- | --- |
| macOS cargo-dist build output | `9d7322c4981155ca94be9091b322b70648e27ed24313d7a873285eb9354860ec` |
| Linux cargo-dist build output | `3f1ec2edc26791baf5f11da8c1cc5bbd89b707d05341a29809ab9bdc0254d4dc` |
| Baseline Homebrew output | `8ce5fe765cd04941183ef1f94dd01ceb9aaf3deabd95519770e1ab00618ef8ee` |
| Candidate Homebrew output and formula tests | `89a459b9371f050e72ae16c4bcb32fcd4e44d05b60812f36c2b5811e3002e76b` |
| First smoke attempt (pairing terminal setup) | `a32836990c9422a3c8100aa3c610e2ee58c0376460b93328f3629e97d26f5b1c` |
| Second smoke attempt (Herdr socket path length) | `39ecddcc9ed2180b119ef6f61cfd000b8cc55861debd8260b75969b955232870` |
| Completed server and Worker smoke summary | `298a9347cbe22e1ee030183334e0c8c9924d3057086040fd381b8d5701c3bf40` |
| Fresh-install server output | `af944fb0a1d87189affa3f5f93558df57f5e0d5ca6df48ce2b92b6bb3c475be8` |
| Upgrade server output | `0b4c05869dc9a2d07115cb6143ebb5a6a83a7446c5ec85b85543c82156560800` |

## Decision

The candidate archive formula passed the local Homebrew gate on Apple
silicon. The hosted release, tap update, and anonymous installation from
the published assets require the separate
[post-publication check](../../release.md#verify-homebrew-installation-and-upgrade).

- **On hold — single-sample Homebrew wall-time observations.** Target: `.github/workflows/homebrew-bump.yml:95` at `642686ae393c22c3bbba8684f7f5fee20922c9e7` (archive formula template). Baseline `674f8398d9412a79681ad6b215f54618686cfae4`; candidate `2f7d42f373e830a95946d91e40f1c482b1193403`. Machine and cache conditions are recorded above. Wall times were 1.856 s for baseline install, 1.891 s for candidate install, and 1.616 s for upgrade, with one invocation per scenario and no matched pairs. A/A and A/B: Not measured. Reason: the timings accompany a functional rehearsal and start from different prefix states. Machine dependence: undetermined beyond this host. Original SHA-256 values are listed above. Revisit under the procedure below.

## Revisit conditions

For the published release, repeat the fresh install and upgrade with the
official tap, verified public checksums, and the same readiness and
Worker connection criteria. For a timing comparison, use the same archive
versions, entry point, prefix and cache state across paired trials and
record elapsed wall time. A timing adoption threshold was not recorded.
