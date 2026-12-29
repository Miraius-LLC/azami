# Tasks

The [Linux rehearsal](../../../docs/experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) verified digest-pinned Compose and non-root systemd deployment, configuration and port overrides, journal output, authenticated HTTP/2, isolated health, and matching-build recovery. The [acceptance inventory](../../../docs/reviews/v0-0-3-acceptance-evidence.md) records fresh-Ledger and interrupted initialization evidence.

## Release candidate

- [ ] On the release image and a directly installed non-root service from a source build, verify effective configuration, credentials and ports, bounded shutdown with active connections, and refusal when the Ledger is unavailable. Verify writes and reads after replacement on both deployments and use the [Stage 1 matrix](../recover-commands-during-server-replacement/tasks.md#1-stage-1--recover-commands-across-a-short-interruption) for same-ID reconciliation.

## Publication

- [ ] Confirm that the public image tag resolves to the approved digest and can be pulled anonymously.
