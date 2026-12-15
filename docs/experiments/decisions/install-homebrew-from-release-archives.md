+++
date = "2026-12-12"
area = "Distribution"
topic = "distribution"
kind = "operations"
title = "Install with Homebrew from public release archives"
status = "Adopted"
experiment = "Replace the source formula with a formula backed by the public release archives for Apple silicon macOS and x86-64 Linux. Verify formula updates using fixtures."
result = "Before advancing the tap, the publication workflow compares the SHA-256 digests in the public release asset metadata with the downloaded checksum files. Fixtures cover source migration, idempotence, and downgrade prevention. Installing or upgrading from the published archive formula remains unverified."
reason = "Install the same release binaries as direct downloads over HTTPS. The source formula required repository access and a Cargo build on each installation machine."
details = "[Homebrew archive formula verification tasks](../../../openspec/changes/archive/2026-12-15-publish-homebrew-release-archives/tasks.md) · [Source formula upgrade rehearsal](../distribution/homebrew-v002-version-upgrade-rehearsal.md)"
+++
