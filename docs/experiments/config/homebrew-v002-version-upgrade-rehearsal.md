# Homebrew version upgrade rehearsal for v0.0.2

## Scope

On 2026-12-12, rehearse an upgrade from the official v0.0.1 source formula
to a local v0.0.2 candidate on Apple Silicon. Stop the old server and
back up its SQLite Ledger before starting the new server with the same
explicit configuration. Check Worker enrollment and reconnection on the
new version, the Homebrew launcher, and the scope of hook uninstall.
Leave interactive Codex sign-in and trust decisions to the operator.

## Builds and fixture

The host reported arm64, macOS 27.2.1, Homebrew 7.0.21, and Rust 1.100.1.
The baseline was a byte-identical copy of the installed v0.0.1 keg,
including its Homebrew receipt. The receipt identifies the official tap
commit `6d8602b70b584d7595bc2805e4601641058541a1` and the pinned source
`674f8398d9412a79681ad6b215f54618686cfae4`. Re-link the copied keg in
the isolated prefix and confirm `azami --version` reports `0.0.1`.

In a disposable checkout of `0de25127914de159bdc56c476c3b1e817d0b5a77`,
update the workspace and workspace lockfile versions to `0.0.2`.
Build a checksummed source archive from the local version commit and
point the isolated copy of the official tap's formula at it. Use a
separate Homebrew prefix, cache, configuration, and HOME. The formula
builds from source with four Cargo jobs and an initially empty Cargo
target directory. The dependency registry cache was copied into the
fixture. The source checkout has no rehearsal tag or remote.

| Build | Source commit | Executable SHA-256 |
| --- | --- | --- |
| v0.0.1 | `674f8398d9412a79681ad6b215f54618686cfae4` | `5504bb249123773da94bf124afd6235603946fc6c18a910994d926a4f98984a1` |
| Local v0.0.2 | `ec0259d74f6dbf1b002529e0f4f9101ae1463a7b` | `245cc978e2e1482dc3d379b9975cba69b2432960170cac49b0f4a246b4784807` |

The candidate source archive SHA-256 was
`5d96ce084dea690d94716f84c151f0a24887695048ac419c431d40f0b37d72cf`.
The local version commit and tap were kept off the remote. The
[release guide](../../release.md#verify-homebrew-installation-and-upgrade)
describes the separate post-publication check.

## Results

The v0.0.1 server reached readiness in 181 ms, rounded to the nearest
millisecond. After it exited, the SQLite backup passed
`PRAGMA integrity_check` and retained migration version 3.

Under the shared queue wrapper, run
`brew upgrade --build-from-source miraius-llc/tap/azami` using the isolated
prefix. This one sample exited 0 in **146.164 s** and switched the launcher
from the `0.0.1` keg to `0.0.2`. The installed launcher reported
`azami 0.0.2`. Wall time covers the queue wrapper and the entire Homebrew
command. The queue reported acquisition after 0 s. Homebrew reported a
40 s build and fetched homebrew/core during the command. That fetch was
not timed separately.

The candidate started against the same SQLite Ledger with the original
`--config` and reached readiness on the first attempt. The Ledger
advanced from migration version 3 to 7 and passed the integrity check.
The v0.0.1 executable has neither Worker enrollment nor hook installation.
Preserving state from those features across a version upgrade first
applies to v0.0.2 clients moving to v0.0.3.

On v0.0.2, Worker join exited 0. The first smoke attempt could not
start the isolated Herdr server because the Unix socket path was too
long. After shortening the fixture runtime path, the Worker used the
saved enrollment. Following a Server and Worker restart, the same Node
ID reconnected with a new connection generation and no second join.

Install the Claude Code and Codex hooks in the isolated HOME. Both used
the stable Homebrew launcher, which resolved to the `0.0.2` keg. Seed
each provider with one synthetic rtk hook and one synthetic Herdr hook.
Uninstall against copies of the installed settings removed the Azami
entry and preserved both synthetic entries exactly in each copy.

## Codex and cleanup

Codex CLI 0.177.1 displayed the sign-in screen in the isolated HOME.
The probe ended there. Completion of first sign-in, whether folder
and hook trust prompts appear again, and live Receipt delivery were
unobserved. These checks require operator sign-in and trust decisions.
The v0.0.1 baseline has no installed hook whose trust status can be
compared across this upgrade.

The fixture processes stopped and both server listeners closed.
Cleanup removed the disposable checkout, tap, kegs, and HOME after
verifying the checksums of the archived results and Ledger backup.
The normal Claude launcher resolved to the same executable before and
after cleanup.
