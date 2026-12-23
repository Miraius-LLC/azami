## 1. Prove the failures before changing startup

- [x] 1.1 Add a CLI integration test with an isolated old remote deployment file. Require one startup refusal to report the retired file and environment entries, the three enrollment keys, and the container runtime mount. Verify that secret values are omitted and neither a Ledger nor a socket is created.
- [x] 1.2 Add a CLI test for the staged configuration check. Exercise a partial enrollment table, a missing runtime directory, and a valid loopback deployment with no live readiness endpoint. Require exit 0 only for valid configurations and no changes to the disposable fixture.

## 2. Implement and verify the local check

- [x] 2.1 Aggregate and classify retired credential, listener, TLS, and enrollment configuration issues without weakening startup. Add `server check-config` with the effective startup flags and reuse the local checks.
- [x] 2.2 Document staged image and Compose invocations in `docs/operations/server.md`, with the three enrollment keys, the private runtime mount, and the separate live readiness probe.
- [ ] 2.3 Confirm the focused tests pass after the fix. Run `mise run check` once at default parallelism on mini or dev and report the actual result.
