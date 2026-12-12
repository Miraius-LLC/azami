+++
date = "2026-12-12"
area = "Distribution"
title = "Install with Homebrew from public release archives"
status = "Adopted"
experiment = "Replace the source formula with a formula backed by the public release archives for Apple silicon macOS and x86-64 Linux. Verify formula updates using fixtures."
result = "The publication workflow checks both archive downloads and their SHA-256 values before advancing the tap. Fixtures cover source migration, idempotence, and downgrade prevention."
reason = "Install the same release binaries as direct downloads over HTTPS. The source formula required repository access and a Cargo build on each installation machine."
details = "[Homebrew publication and verification tasks](../../../openspec/changes/publish-homebrew-release-archives/tasks.md) · [Homebrew upgrade rehearsal](../config/homebrew-v002-version-upgrade-rehearsal.md)"
+++
