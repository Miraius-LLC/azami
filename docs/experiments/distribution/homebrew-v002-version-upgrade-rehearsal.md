+++
[[trials]]
date = "2026-12-12"
topic = "distribution"
trial_kind = "wall"
title = "Homebrew version upgrade and readiness baseline"
status = "On hold"
reason = "The isolated version upgrade check recorded individual startup and upgrade times without matched pairs."
anchor = "trial-records"
revisit_when = "Repeat the version upgrade from the same copied keg and fixture with matched cache state, recording queue and readiness separately."

[[trials]]
date = "2026-12-12"
topic = "distribution"
trial_kind = "wall"
title = "Homebrew live Delivery upgrade timing baseline"
status = "On hold"
reason = "The live run verified Delivery and Receipt behavior and provides one upgrade duration."
anchor = "trial-records"
revisit_when = "Repeat the same live upgrade fixture under fixed cache and host conditions and preregister paired upgrade and reconnect timing criteria."
+++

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

In a disposable checkout of `73093d8a407173088f250103692dc286d91252b9`,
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

Run `brew upgrade --build-from-source miraius-llc/tap/azami` using the
isolated prefix and a shared build queue. This one sample exited 0 in **146.164 s** and switched the launcher
from the `0.0.1` keg to `0.0.2`. The installed launcher reported
`azami 0.0.2`. Wall time includes queue wait and the entire Homebrew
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

## Live Delivery and Receipt follow-up

A second Apple Silicon trial used the same official v0.0.1 keg and
an isolated Homebrew prefix and local tap. The v0.0.2 candidate came
from a local version-only commit, `5f9674a57ad953f7451621b1f4aa072478fec062`,
based on `ca3164dd7a549e1b265bd3c34b8ecc2b0a6c03f5`. The commit and tap
stayed local. One `brew upgrade` took 139.974 s and exited 0. The
launcher reported `azami 0.0.2`. The upgraded Server opened the same
SQLite Ledger and the installed Worker registered and connected.

| Agent | Delivery | Observation |
| --- | --- | --- |
| Codex | `delivery:brew-live-codex-path` | One exact response and one matching `turn_started` Receipt with `agent_hook` provenance. |
| Claude Code 2.1.346 | `delivery:brew-live-claude-receipt` | One exact response and one matching `turn_started` Receipt with `agent_hook` provenance. |

The operator signed in to Codex and approved the fixture hooks when
Codex displayed its review prompt. That prompt followed the addition
of the Herdr integration. Codex showed no further trust prompt during
the successful Delivery. The first Delivery was deferred as
`no_eligible_native_route` without input. Adding Codex to the fixture
Worker's command path and restarting that Worker enabled the route
for the next Run.

Claude Code's OAuth login failed twice with the isolated HOME. The
operator unlocked the login Keychain and signed in with the normal
HOME and an isolated `CLAUDE_CONFIG_DIR`. The fixture created a separate Keychain item. The modification
timestamp of the existing item predated the fixture login and stayed
the same through cleanup.

The original Claude Delivery, `delivery:brew-live-claude`, remained
`handoff_outcome_unknown` with no observed response, approval dialog,
or Receipt. The fixture kept that outcome and never resent the Delivery.
In a separate diagnostic Run after restarting Claude in the same pane
with `crossSessionInbound` set to `accept`, Claude logged
`session_id mismatch` and dropped the input. The submitted ID matched
Herdr's reported ID, while the Claude PID registry and socket agreed on
a different ID. A fresh pane reported the same ID as the Claude
registry and returned the exact response. The underlying reason for
the stale Herdr identity in the reused pane remains unverified.

As in the [earlier macOS trial](../worker/direct-tls-worker-acceptance.md#live-claude-code-delivery),
setting `XDG_RUNTIME_DIR` on Claude Code moved the socket out of the
private `/tmp/cc-socks` directory checked by the Worker. Leave the
Claude process on its default socket path and pass the fixture
`XDG_RUNTIME_DIR` to the Receipt hook alone. An intermediate fresh-pane
trial returned a response but had no Receipt because its fixture hook
used the Codex-specific socket argument without a Codex home. With
the environment set on the Claude hook and a fresh pane, the final
Run produced both the response and Receipt in the table.

Cleanup stopped the isolated Server, Worker, and Herdr session and
removed the kegs, temporary tap, and fixture HOME. It verified the
normal Claude launcher and the normal Claude and Codex settings
against their baselines. The fixture Keychain item was retained for
separate cleanup after review. The official v0.0.2 formula
upgrade is a separate post-publication check.

## Trial records

- **On hold — first version-upgrade and readiness baseline.** Targets: `apps/server/src/lib.rs:333` for the readiness probe and `docs/release.md:158` for the Homebrew upgrade procedure, both at the candidate's base revision `73093d8a407173088f250103692dc286d91252b9`. Baseline `674f8398d9412a79681ad6b215f54618686cfae4`; version-only candidate `ec0259d74f6dbf1b002529e0f4f9101ae1463a7b` based on `73093d8a407173088f250103692dc286d91252b9`. Conditions: Apple silicon macOS 27.2.1, copied v0.0.1 keg and registry cache, initially empty candidate Cargo target, four Cargo jobs; VM, CPU affinity and host load were not recorded. Result: one baseline readiness sample of 181 ms and one `brew upgrade` sample of 146.164 s including queue wait; candidate readiness and reconnect elapsed time, A/A and A/B: Not measured. Reason: functional upgrade and reconnect observations came from a release rehearsal with zero matched timing pairs. Machine dependence: timing dependence is undetermined beyond these conditions. Executable and archive SHA-256 values appear in Builds and fixture; original timing log SHA-256 was not recorded there. Resume with the same backup and configuration fixture, fixed cache and queue boundaries, and repeated comparisons of readiness or reconnect wall time from the same entry point. A timing adoption threshold was not recorded.
- **On hold — live follow-up upgrade baseline.** Target: `docs/release.md:158` (Homebrew upgrade procedure at the candidate's base revision). Baseline `674f8398d9412a79681ad6b215f54618686cfae4`; version-only candidate `5f9674a57ad953f7451621b1f4aa072478fec062` based on `ca3164dd7a549e1b265bd3c34b8ecc2b0a6c03f5`. Conditions: Apple silicon and isolated Homebrew prefix and tap; VM, CPU affinity, concurrent work, load and cache state were not recorded. Result: one upgrade, 139.974 s, exit 0, zero matched pairs; A/A, A/B and reconnect elapsed time: Not measured. Reason: the run established functional Delivery and Receipt behavior; no timing comparison was made. Machine dependence: undetermined. Original timing log SHA-256: not recorded. Resume under the same fixture and entry point with controlled cache and queue state and repeated upgrade wall times. A timing adoption threshold was not recorded.
