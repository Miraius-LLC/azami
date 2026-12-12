# Homebrew source upgrade rehearsal for v0.0.2

## Plan recorded on 2026-12-12

Test a fresh source install and a separate upgrade from `1a419803` to
`5e929567` on Apple Silicon. Use local taps and isolated Homebrew
installations. Keep the releases, tags, taps, and installation receipts
local. Use the source formula pattern in the
[release guide at the candidate commit](https://github.com/Miraius-LLC/azami/blob/5e929567fedc28b08249ecc53005b4f51c9c7848/docs/release.md#verify-homebrew-installation-and-upgrade).
The two commits have the same manifest version. Use a local formula
revision to distinguish the candidate keg during the upgrade.

Use a disposable loopback SQLite server, Worker credentials and receipt
socket. Keep the existing Worker running. Back up the regular Claude Code
and Codex settings before installing hooks. Compare unrelated hook entries
before installation, after installation, and after uninstall. Verify that
the launcher embedded in the installed hook still resolves after the
upgrade. Record whether each agent actually delivers a Receipt and whether
Codex requires an operator to trust the hook.

Record one wall-clock sample for each install and upgrade, and measure
readiness from process start and enrollment from the start of
`azami worker join`. Treat the timings as samples for this rehearsal.
Record failed or unobserved steps alongside completed steps. Use the
shared check queue on the Mac and keep build output in the dedicated
worktree.

## Build and installation observations

The host reported arm64, macOS 27.2.1, Homebrew 7.0.21, and Rust 1.100.1.
Each formula fetched its pinned commit from a local Git clone with local
rehearsal tags. The formula used the host's pinned Rust toolchain and
four Cargo jobs. Both installations used the same isolated Homebrew
cache for Rust output. The fresh candidate had a separate tap and Cellar.
The existing Homebrew prefix and tap were outside the rehearsal.

The first baseline install failed because the Homebrew sandbox rejected
the Cargo target directory. The retry placed the target inside Homebrew's
writable cache, under the dedicated worktree. The successful baseline
install ran first with an empty build-output directory in that cache.
The fresh candidate install ran second and reused the populated build
cache. The failed attempt had already fetched some dependencies.
Their elapsed times cover `brew install` after acquiring the shared
queue slot. The two samples represent different cache conditions.

| Install | Revision | Keg | Exit | Elapsed |
| --- | --- | --- | ---: | ---: |
| Baseline for upgrade | `1a419803` | `0.0.1` | 0 | 38 s |
| Fresh candidate | `5e929567` | `0.0.1_1` | 0 | 29 s |

Both installed executables reported `azami 0.0.1`, the unchanged manifest
version. The candidate's local formula revision distinguished its keg.
The fresh candidate check covered the install and CLI version. The
separate upgrade trial covered server readiness and Worker enrollment.
The isolated installation covers the local source formula. Published tap
verification is a separate release step.

## Upgrade, enrollment, and hook settings

After both installs, the timed upgrade ran from the installed baseline
to the candidate keg and reused the warm isolated Cargo build cache.
The first live attempt stopped when the pairing harness failed to
collect the expected terminal output. Both settings files were restored.
In the second attempt, keeping the pseudo-terminal open until collection
completed allowed the harness to pass the pairing input to join
without writing it to the record.

| Step | Exit | Elapsed |
| --- | ---: | ---: |
| Baseline server readiness | 0 | 182 ms |
| Worker join against the baseline server | 0 | 32 ms |
| Candidate `brew upgrade` | 0 | 137.10 s |
| Candidate server readiness | 0 | 195 ms |

Each timing is one sample. Readiness covers process launch to the first
successful probe and used 150 ms polling. The join timing excludes
pairing. The upgrade timer started before the shared queue wrapper
and stopped after `brew upgrade` exited. Cargo reported 27.62 s for
the release build. The captured timings leave the rest of upgrade
wall time, including the queue wait, without a separate breakdown.
After the server and Worker restarted from the candidate keg, the
Worker connected using its saved enrollment.

The regular Claude Code and Codex hook files were backed up before
installation. Each installed file contained one Azami-owned hook
pointing to the isolated Homebrew launcher. Its contents were identical
before and after the upgrade. The launcher resolved first to the
`0.0.1` keg and then to `0.0.1_1`. The two executable SHA-256 digests
also matched, consistent with the documentation-only difference between
the source commits.

| Preserved entries | Claude Code | Codex |
| --- | ---: | ---: |
| rtk | 3 of 3 | 1 of 1 |
| Herdr | 1 of 1 | 1 of 1 |

These counts matched at installation and after `azami uninstall hooks`.
Uninstall removed the single Azami-owned entry from each file. After the
comparison, both original settings files were restored byte for byte.

## Live Receipt status

Receipt delivery across the upgrade remains unverified for both agents.
Codex stopped at the project trust prompt for the rehearsal directory,
before any hook trust prompt was observed. Claude Code displayed an
introductory confirmation and its session had no confirmed binding in
the Worker observation. Both confirmations were left to the operator.
The disposable Ledger recorded no Formation events in this attempt.

## Cleanup

The trial server, Worker, and named Herdr server were stopped. A later
probe confirmed that the trial API, health port, and receipt socket
were closed. Both normal hook files were restored. A post-trial check
also found the existing Worker still running. The local taps, local source tags,
isolated kegs, backups, and disposable database and credentials remain
in the private rehearsal directories for evidence. The release tap and
the existing Homebrew launcher were unchanged.
