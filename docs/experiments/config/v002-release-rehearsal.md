# v0.0.2 release rehearsal

The December 12, 2026 rehearsal used develop at
`7ad1c9b9ffcc1e12d886ed1f38c0affda5b95748` and followed
[Rehearse without publishing](../../release.md#rehearse-without-publishing).
The rehearsal used a disposable checkout. Its local candidate commit
`db6a545d393c8268e32ee41911bacbc74582ef27` held a matching manifest and
lockfile, plus a dated v0.0.2 section containing the reviewed Unreleased
entries. The version edits and the dated section stayed in that checkout.
The local tag refs matched before and after. No branch or tag was pushed,
and no Release or assets were published.

## Local results

- Verified the Linux x86-64 cargo-dist executable archive against its
  release checksum and confirmed `dist --version` was the pinned 0.33.0.
  `dist plan --tag v0.0.2 --output-format=json` exited 0 and selected
  `v0.0.2`. In addition to both files in each row, the plan included the
  combined `sha256.sum`. The plan did not build or checksum archives.

  | Release target | Runner | Archive | Checksum |
  | --- | --- | --- | --- |
  | Linux x86-64 (`x86_64-unknown-linux-gnu`) | `ubuntu-22.04` | `azami-x86_64-unknown-linux-gnu.tar.xz` | `azami-x86_64-unknown-linux-gnu.tar.xz.sha256` |
  | Apple silicon macOS (`aarch64-apple-darwin`) | `macos-15` | `azami-aarch64-apple-darwin.tar.xz` | `azami-aarch64-apple-darwin.tar.xz.sha256` |

- `mise exec -- cargo run --quiet --locked --package xtask -- check-release-version v0.0.2 <commit>`
  exited 0 for the matching candidate. With the base manifest it exited
  1 and identified the old workspace version, 0.0.1. With the candidate
  manifest and the old lockfile it exited 1 and identified the first
  mismatched workspace lockfile entry, `azami-formation` at 0.0.1.
- The [release notes preview](../../release.md#release-notes) used
  `.config/develop-tools/resolve release release-notes render --from v0.0.1 --to <candidate-sha> --tag v0.0.2 --no-ai`. It
  exited 0 and rendered an upgrade summary and the dated section
  (256 lines, 16,647 bytes). The generated compare link refers to the
  planned tag.

| Retained local output | SHA-256 |
| --- | --- |
| Plan JSON | `e4860be966bead5f71299375240dad8da4182d3e342859d72f8158d1bd5de1ca` |
| Release notes preview | `d467a4c71b3aff58641b983e5b00ab2e57e08e14275acbc04a0a9ad304214af6` |

## Platform workflow

[Platform check](https://github.com/Miraius-LLC/azami/actions/runs/48902084121)
was manually dispatched from `develop`. The run's head SHA matched the
rehearsal base. The planning job passed.

- [Linux](https://github.com/Miraius-LLC/azami/actions/runs/48902084121/job/150395514421)
  passed. Nextest ran 550 tests, all passed, with 29 skipped. The
  workspace doc-test step passed.
- [macOS](https://github.com/Miraius-LLC/azami/actions/runs/48902084121/job/150395514582)
  failed in nextest (551 passed, 2 failed, 29 skipped, exit 100).
  `observing_worker_recovers_when_herdr_starts_late` exited before Herdr
  recovery with `worker_receipt_socket_path_too_long`.
  `owner_only_listener_forwards_framed_reports` failed with
  `path must be shorter than SUN_LEN`. Both failures occurred before
  the tests reached the behaviors they were meant to exercise.
- [Plugin API compatibility](https://github.com/Miraius-LLC/azami/actions/runs/48902084121/job/150395436254)
  passed. cargo-semver-checks 0.52.0 compared the public `azami-plugin`
  API at the develop commit against `v0.0.1`, assuming a minor release.
  The log reports 208 checks passed, 71 skipped, and no required
  semver update.

The workflow did not validate macOS on this commit. Both failures came
from test fixtures, not the default socket location: without
`XDG_RUNTIME_DIR`, the Worker receipt socket path is 33 bytes. After the
fixtures moved to unique short temporary directories, a
[second platform run](https://github.com/Miraius-LLC/azami/actions/runs/48905069036)
passed on Linux and macOS, and the plugin API comparison passed again.
That run's tree matches `develop` at `772a8a4b`.
