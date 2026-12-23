# Design

## Context

`Config::resolve` currently returns immediately on the first retired credential
setting. The non-loopback TLS and authentication guard runs later in
`serve_inner`. The TOML schema also rejects an incomplete enrollment table
before startup can report the other missing fields. `server check-ready` reads
the configuration but then calls the loopback health listener. A response from
the running Server does not validate the candidate's startup settings.
`server migrate` opens the Ledger.

## Goals / Non-Goals

- Share local checks between startup and a configuration-only invocation.
- Keep the same non-loopback authentication and filesystem requirements.
- Keep database connectivity, migrations, socket binding, and readiness checks
  at their existing entry points. Preserve malformed TOML and unknown-key
  rejection.

## Decisions

Collect a short list of typed configuration issues from the effective layered
settings. Decode presence of the enrollment fields separately so absence can be
reported together. Validate the settings that are present, including the TLS
pair, HTTPS origin, bootstrap digest format, and absolute runtime directory.
Use the same resolved listen address and overrides as startup to determine
whether TLS and enrollment are mandatory. Preserve any existing explicit
configuration requirements for loopback enrollment. Return a non-retryable
diagnostic via the existing CLI failure formatter, using only field names and
fixed corrective guidance.

Use `server check-config` because readiness is a live probe. Share the startup
checks for listener configuration, TLS files, and runtime directory ownership
and mode. Reuse the directory check from enrollment setup without taking its
lock or probing by writing a file. The running Server still enforces ownership
and permissions when it creates its endpoint. Check the configured Ledger URL
requirement without opening the Ledger or logging the URL. Document staging
with the candidate image and the same deployment file, TLS mounts, runtime
mount, service UID, environment, and bind overrides.

## Risks / Trade-offs

A local validation cannot confirm ports will be free after cutover or that the
Ledger will accept the candidate. Keep the existing migration and readiness
steps. A malformed document or unreadable file must be fixed before the
candidate can inspect individual values. A private runtime directory may be
provided by an owner-only directory on Linux or macOS, or by the release
container's tmpfs mount. The check does not require tmpfs on the host.
