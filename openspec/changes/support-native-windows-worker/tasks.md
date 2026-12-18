# Tasks

## 1. Enroll and restart the foreground Worker

- [ ] 1.1 Add the Windows Credential Manager Worker store and protected
  LocalAppData files at the existing configuration boundaries. Verify the
  supported filesystem, permissions, atomic replacement, and recoverable
  enrollment across the file and credential stores.
- [ ] 1.2 Enable approved-code Worker join, recovery, trust import and
  foreground start with hidden code input, pinned origin trust and normal TLS
  name validation. In `windows_protected_state.rs`, keep early refusal tests
  for unsupported invocations with stdin open and no connection or writes
  allowed. Add supported Worker fixtures for valid, missing, broken and
  unreadable matching CA slots, including a dangling junction and a held file.
  Verify no public-root fallback or connection on a broken or unreadable slot.
  Keep parser and explicit-Operator tests, including a missing credential.
- [ ] 1.3 On standard-user Windows 11 x64, enroll with Operator approval and
  restart the foreground Worker after sign-out with the same Node.
  Verify interrupted local writes, the private-CA path and ordinary TLS.

## 2. Complete a Task from an authorized native Codex seat

- [ ] 2.1 In a standard-user logon, verify live identity with a read-only
  observer before enabling Member commands. Record the identity source and
  lifetime. Test an A→B thread switch in the same PID, late A signal,
  adjacent pane, and relogon. If an identity-only hook is needed, verify
  its minimal payload and normal Codex approval. Stop stage 2 if the
  evidence cannot distinguish any of these cases.
- [ ] 2.2 Add Windows Herdr named pipe observations with same-logon
  verification and preserve existing Member authorization. Test that the
  manual Worker only advertises connection generation and observations and
  that the Server defers with Worker incompatibility before reserve.
  Exercise missing capabilities, old Windows CLI, and old coordinator
  within the normal compatibility window. Assert no unsupported mutation
  or fallback. Verify existing macOS and Linux Delivery still works.
- [ ] 2.3 Start with an empty standard-user Windows profile, enroll with
  approval, and use a coordinator in a separate terminal to seat the Member
  and create a Task. List it and write a Result in the Windows seat, then
  read and close it from the coordinator. Verify no Receipt or Receipt hook
  is used. Document this path in getting started and operations.

## 3. Publish the manual workflow through WinGet

- [ ] 3.1 Add the Windows MSVC ZIP to the shared release and candidate
  tooling. Before an RC or stable tag, record the exact SHA, final ZIP
  digest and provenance, Authenticode decision, and standard-user
  local-manifest install and upgrade. If signing is required, sign
  before forming the final ZIP and verify those final bytes.
- [ ] 3.2 Exercise restart, the manual workflow and uninstall on an
  installed Windows build. Publish the WinGet manifest against the verified
  stable ZIP after the assets are public. Record catalog status separately
  from Homebrew and mise.
- [ ] 3.3 Verify macOS Homebrew and Linux mise installation and upgrade
  from the same release with the documented shell setup. Retain Linuxbrew
  tap behavior. Test that a pending or rejected WinGet manifest does not
  gate either other channel.

## 4. Enable conditional automatic Delivery

- [ ] 4.1 Resolve the upstream contract in the design. Demonstrate against
  an already running TUI that the supported route validates the intended
  process and live thread at input, including an in-process thread change.
  Keep automatic input disabled until this verification succeeds.
- [ ] 4.2 Wire the verified route into the existing Delivery permit and
  recovery flow. Admit the input, pause before input, suspend through lease
  expiry, resume, and assert zero input and no Receipt for that attempt.
  Also test a stale target and lost confirmation after possible input. Verify no automatic resend
  or alternate route in the indeterminate case.
- [ ] 4.3 Add same-logon Receipt IPC, correlate the provider event with the
  admitted Delivery, and persist the queue in protected LocalAppData. Verify
  disconnect/restart recovery, ACK, and one recorded Receipt.
- [ ] 4.4 Test an installed Windows Receipt hook across WinGet upgrade
  without rerunning hook installation. Verify a real Task-to-Receipt and
  Result-to-close workflow before enabling Windows automatic input in a
  release.
