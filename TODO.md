# TODO

Remove each goal when its close condition is met. Keep evidence in the
linked review, experiment, or change.

## Talk without effort

This comes before every release item.

- [ ] **Keep seats and delivery working after a conversation changes.** Close when the [remaining installed cases](docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) preserve the seat and work, refuse old authority, and deliver complete Messages, Tasks, and Reports with correct waiting status and no repeat input.

## Respond at once

- [ ] **Keep everyday commands responsive.** Close when representative [baseline commands](docs/experiments/cli/startup/command-latency-baseline.md) that wait for neither Delivery nor Result have warm median and p95 below 0.5 seconds, with a measured cause and decision for each p95 at or above 0.1 seconds.

## Qualify and release v0.0.3

- [ ] **Qualify installation in clean logins.** Close when the same candidate passes [installed-platform acceptance](docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) through Homebrew, the Linux mise global link, and the Windows package, covering registration, login startup, public-root TLS, matching hooks and skills, use, update, and removal.
- [ ] **Replace the Server and Worker separately during work.** Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.
- [ ] **Publish v0.0.3.** On hold, with no date. Close when the exact release build satisfies the [release criteria](docs/roadmap/v0-0-3.md#completion-criteria), including the full-day trial, and completes the [publication checks](docs/release.md#prepare-and-publish-later-releases).

## After v0.0.3

- [ ] **Qualify updates from the previous stable release.** Close when release checks require its protocol baseline, allow only listed retirements, and carry a Message, Task, and Result across the current Server and previous CLI and Worker. See [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).

See the [next-release verification list](docs/roadmap/v0-0-3.md#next-release-verification).
