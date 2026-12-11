# TODO

## v0.0.2

- [x] Pass the six [single-host acceptance checks with SQLite](docs/experiments/formation/single-host-acceptance.md#acceptance-status).
- [x] Implement the PostgreSQL 19 Formation Ledger and pass the [SQLite and PostgreSQL 19 contract checks in CI](docs/release/v0-0-2.md#release-verification).
- [ ] Run the [second-machine Worker acceptance check](docs/experiments/formation/single-host-acceptance.md#second-machine-worker-acceptance) with a PostgreSQL 19 Ledger. Connect directly over TLS using a publicly trusted server certificate. For a tailnet deployment, use a certificate issued through Tailscale. In both server and Worker placements, deliver an Assignment to each live Claude Code and Codex pane in Herdr and record matching Receipts and Member reports.
- [ ] [Rehearse the v0.0.2 release](docs/release.md#rehearse-without-publishing) by checking the artifact plan, validating the release version, and previewing the release notes.
- [ ] After release approval, [publish v0.0.2](docs/release.md#prepare-and-publish-later-releases), verify the tag, notes, Linux and macOS archives and checksums, then smoke-test the installed CLI, server, and Worker via the archive, Homebrew, and mise.
