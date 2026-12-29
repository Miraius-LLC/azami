# Tasks

## Consolidated acceptance

- [ ] On installed macOS and standard-user Windows candidates, use `azami node add SERVER` against a trusted private CA, an unknown CA and a wrong-name endpoint. Also verify the Windows public-root path. Confirm no registration on refusal, isolated origins, and recovery through protected local Server administration.

The [Linux rehearsal and follow-up](../../../docs/experiments/server/operational-replacement-acceptance.md#installed-linux-and-server-rehearsal) cover the Linux trust and rejection controls. Installed [macOS reconnect and restart](../autostart-services/tasks.md#1-macos-worker) and [Windows credential interruption and relogon](../support-native-windows-worker/tasks.md#1-enroll-and-restart-the-foreground-worker) own the respective continuity checks.
