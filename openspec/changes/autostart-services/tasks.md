# Tasks

## 1. macOS Worker

- [ ] Reboot a clean installed Worker and verify one owned registration, a new PID, the same Node, and accurate status. Disconnect and reconnect with live work to verify scoped Member authority, a fresh generation and snapshot, stale-observation refusal, and recovery of the original Receipt. Check that `azami node add SERVER` configures login startup and `azami node delete` removes the registration and selected credential. On the installed macOS candidate, use `azami node add SERVER` against a trusted private CA, an unknown CA, and a wrong-name endpoint. Confirm refusal creates no registration, origins stay isolated, and recovery works through protected local Server administration.

See [reported reboot and login](../../../docs/reviews/worker-autostart-macos.md#reported-reboot-and-login) for the earlier reboot and the gap on the fixed build.

## 2. Linux Worker

- [ ] On the installed candidate in a disposable login, verify service restart and typed journal failure reporting.

The [Linux rehearsal](../../../docs/experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) verified relogin, late provider delivery with one Receipt, and uninstall and cleanup.

Server service verification is in the [next-release roadmap](../../../docs/roadmap/v0-0-3.md#next-release-verification).
