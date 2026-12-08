# Proposal

## Why

Pushes to the development branch need documentation and secret checks
alongside the existing Rust and PostgreSQL checks. The same checks should
cover contributions before merge, including pull requests from forks.

## What Changes

- Run documentation validation and a redacted Git history scan on pushes to
  `develop` and on pull requests targeting `develop` or `main`.
- Call the existing Rust and PostgreSQL workflow once for these events.
  Keep its direct push trigger on `main` and keep platform checks independent.
- Use public tools and read-only repository permissions for pull requests.

## Capabilities

### New Capabilities

- `develop-ci` defines event routing, check coverage, and fork permissions.

### Modified Capabilities

None.

## Impact

The change affects GitHub Actions, the documentation checker configuration,
and the contributor guide. The Rust job retains its PostgreSQL service and
existing build caches.
