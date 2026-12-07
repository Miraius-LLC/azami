+++
date = "2026-12-07"
area = "Distribution"
title = "Publish release archives and SHA-256 checksums"
status = "Adopted"
experiment = "Publish archives and their SHA-256 checksums as release assets."
result = "The release workflow publishes archives and checksums without an installer."
reason = "Keep the installation path free of automatic shell startup edits. Revisit the installer when cargo-dist can leave PATH alone by default."
details = "[Release distribution specification](../../../openspec/changes/distribute-release-binaries/specs/release-distribution/spec.md)"
+++
