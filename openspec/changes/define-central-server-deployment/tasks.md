# Tasks

## 1. Shared server startup

- [ ] Verify the release image and directly installed non-root service use the effective deployment configuration, credentials and port overrides. Cover bounded shutdown with active Worker and client connections, recoverable requests, the effective health port and an unavailable Ledger.
- [ ] Qualify a fresh Ledger and interrupted initialization on SQLite and PostgreSQL 19. Verify the migration lock, redacted failures, an incompatible Ledger refusal and restore with a matching build.

## 2. Deployment packaging

- [ ] Rehearse a digest-pinned Linux amd64 image with the documented TOML and PEM mounts, UID 10001, HTTP/2, authentication, and health isolation. Verify the source build and direct systemd installation, including environment overrides and journal output.
- [ ] Verify the approved public image tag resolves to the recorded digest and is available for anonymous pull.

## 3. Deployment acceptance

- [ ] Measure cold startup against an already migrated PostgreSQL database and run longer migrations separately. Compare the current acceptance matrix for both backends.
- [ ] Run both documented deployments on the release build and verify writes and reads after replacement. Reuse the [replacement acceptance](../recover-commands-during-server-replacement/tasks.md) for same-ID reconciliation.
