# Tasks

## 1. Enroll and restart the foreground Worker

- [ ] In a fresh standard-user Windows 11 x64 logon, approve `azami node add SERVER` once, verify interrupted credential writes against the Credential Manager inventory, and sign out and back in. Repeat setup and verify one owned login task, one console-free Worker on the same Node, saved enrollment and trust, and distinct registration, process, and connection status. Verify bounded cooperative restart and `azami node delete` preserve foreign tasks and configuration. Reuse [native TLS enrollment checks](../use-code-enrollment-only/tasks.md#consolidated-acceptance).

## 2. Complete a Task from an owned Codex conversation

- [ ] On the installed standard-user candidate, qualify the dedicated Herdr pane and live Codex stdio launch. Record the pre-prompt thread and Picker result, approval, refusal, interruption and exit. With a separate coordinator, verify seated status, Task pickup, Result and closure with zero automatic permits and start Receipts. Across Worker replacement and the release restore checks, retain Member status, Report authority and the original subscription, and refuse old authority. Verify typed refusal when shared entry or status capability is missing. Use the [installed walkthrough](../../../docs/architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).
- [ ] Verify the same-logon boundary against another user, another logon of the same account, a stale generation, reused ID, adjacent pane, and relogon. Exercise disconnect, ownership capability, manual deferral before reserve, and refusal of missing capabilities without fallback. Preserve eligible Unix Delivery.

The [Windows workflow record](../../../docs/reviews/windows-manual-workflow-acceptance.md) records a scripted App Server round trip and a failed live Codex control. The [stock-TUI trial](design.md#stage-2-live-identity-trial) records the earlier same-PID failure. [Windows coordinator creation](../use-enrolled-nodes-for-daily-operations/tasks.md#2-cover-one-registration-and-daily-operations) is a separate installed workflow.

## 3. Publish the manual workflow through WinGet

- [ ] Retain the exact unsigned v0.0.3 candidate ZIP and record its workflow run, attempt, commit, digest and build provenance. Use the local WinGet manifest to install and upgrade it on the same standard account as the manual workflow. Verify the workflow after reboot, then uninstall. Qualify the matching macOS Homebrew and Linux mise artifacts, including Linuxbrew tap behavior.
- [ ] Bind the approved run, attempt and digest to the annotated tag. Verify tag publication refuses mismatched run, commit, version, ZIP or attestation, then compare the retained and published ZIP and verify provenance on all three platforms.

## After v0.0.3: Published channel verification

- [ ] Submit the WinGet manifest for the verified stable ZIP and verify the published channel, official Homebrew tap, and public mise archives. Homebrew and mise remain available during a WinGet catalog delay.

[Windows Codex outside Herdr](../../../docs/roadmap/v0-0-3.md#next-release-verification) remains a later verification item.
