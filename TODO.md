# TODO

Remove each goal when its close condition is met. Keep evidence in the
linked review, experiment, or change.

## Talk without effort

This comes before every release item.

- [ ] **Keep seats and delivery working after a conversation changes.** Close when the [installed seat and delivery checks](docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) pass.

## Respond at once

- [ ] **Recheck everyday HTTPS after the next rollout.** Use the [11-form HTTPS baseline](docs/experiments/cli/startup/release-cli-latency-comparison.md#results) for comparison. Close when the same forms meet the [response targets](docs/experiments/cli/startup/command-latency-baseline.md#everyday-https-recheck) under matched conditions.

## Bring every window into the Team

- [ ] **Verify Antigravity after the regular rollout.** Close when the [installed workflow](docs/roadmap/v0-0-3.md#remaining-release-work) passes with the real agent. Real-agent validation on Linux remains open.
- [ ] **Coordinate a Team from Windows.** Close when a Team created in an ordinary Windows terminal completes a Task and a Message round trip on a [clean Windows login](docs/roadmap/v0-0-3.md#remaining-release-work).

## Qualify and release v0.0.3

- [ ] **Qualify installation in clean logins.** Close when the same candidate passes [installed-platform acceptance](docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) through Homebrew, the Linux mise global link, and the Windows package.
- [ ] **Replace the Server and Worker separately during work.** Close when the [operational replacement checks](docs/experiments/server/operational-replacement-acceptance.md#passing-a-cycle) pass with TLS, a verified fallback, and uninterrupted effects and Receipts.
- [ ] **Publish v0.0.3.** On hold, with no date. Close when the exact release build satisfies the [release criteria](docs/roadmap/v0-0-3.md#completion-criteria), including the full-day trial, and completes the [publication checks](docs/release.md#publication-checks).

## After v0.0.3

See the [next-release verification list](docs/roadmap/v0-0-3.md#next-release-verification).
