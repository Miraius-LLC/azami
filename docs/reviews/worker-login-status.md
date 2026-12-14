# Worker login status regression

The fixture in `apps/azami/src/worker_service/fixtures/launchctl-after-login.txt`
is derived from the operator-supplied post-login launchctl output. Personal
paths, PATH contents, the agent socket identifier and PID were replaced with
fictional values. The nested LWCR requirements and surrounding structure remain.

The parser recognizes both `= {` and `=> {` containers. Restart/uninstall no
longer treat an absent PID alone as proof of termination: a loaded job must also
have a stopped state. Ambiguous evidence before stopping or during stop polling
returns the existing typed manager-unavailable failure without kickstart,
bootout or retiring registration files. The confirmed stopped case remains usable.

Verification on macOS:

- Both new regression tests fail against the original production source
  (exit 101 each), and pass after restoring the fix.
- Focused Worker service suite: 38 passed, 3 existing OS tests ignored, exit 0.
- `mise run check`: exit 0, 748 passed, 36 skipped.
- OpenSpec strict validation: exit 0, 42 passed. `git diff --check`: exit 0.
- The first fixture-generation attempt had a replacement error and failed its
  expected PID assertion; it was corrected before the regression runs above.
- Real LaunchAgent operations, post-fix daily status, Linux execution and
  PostgreSQL integration were not run. No daily services or settings were changed.

The separately reported operator reboot acceptance is recorded in
`docs/worker-service.md`; it does not claim post-fix status verification.
