## 1. Windows service integration

- [x] 1.1 Expose install, status, restart and uninstall on Windows and route
  them to the Windows Worker service adapter.
- [ ] 1.2 Register and inspect the limited interactive login task. Persist
  protected ownership and launch metadata. Test idempotent installation and
  refusal of a conflicting task.
- [ ] 1.3 Run the existing enrolled Worker loop with authenticated local
  shutdown. Verify instance and connection status. Test stale state, graceful
  restart, and a shutdown failure that leaves no replacement instance.
- [ ] 1.4 Verify that uninstall removes only the owned task after the Worker
  exits, preserving existing enrollment, trust, configuration and logs.
- [x] 1.5 Document the Windows lifecycle in getting-started and update platform
  descriptions that refer to manual Worker startup.

## 2. Verification

- [ ] 2.1 Run focused Windows coverage for scheduler state, the current
  instance, and the existing Credential Manager and private CA paths. Use
  observable state transitions and absolute deadlines. Preserve default test
  parallelism and record the first result.
- [ ] 2.2 On native Windows, use an isolated interactive account and Server
  to enroll, install, sign out and sign in again, then verify automatic
  connection, status, restart and uninstall. Verify no managed Worker starts
  on the next sign-in after uninstall. Preserve the ordinary deployment.
- [ ] 2.3 Run the standard macOS and Linux checks and the full native Windows
  check. Record the commit, counts, exit codes and any skipped checks.
