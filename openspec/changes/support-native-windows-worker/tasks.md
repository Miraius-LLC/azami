# Tasks

## 1. Enroll and restart the foreground Worker

- [x] 1.1 Add the Windows Credential Manager Worker store and protected
  LocalAppData files at the existing configuration boundaries. Verify the
  supported filesystem, permissions, atomic replacement, and recoverable
  enrollment across the file and credential stores.
- [x] 1.2 Enable approved-code Worker join, recovery, trust import and
  foreground start with hidden code input, pinned origin trust and normal TLS
  name validation. Check both enrollment capabilities before Start, Resume,
  Complete or persisting new pending state. Verify missing capabilities leave
  existing pending state intact. In `windows_protected_state.rs`, keep early
  refusal tests for unsupported invocations with stdin open and no connection
  or writes allowed. Add supported Worker fixtures for valid, missing, broken and
  unreadable matching CA slots, including a dangling junction and a held file.
  Verify no public-root fallback or connection on a broken or unreadable slot.
  Keep parser and explicit-Operator tests, including a missing credential.
- [ ] 1.3 On standard-user Windows 11 x64, enroll with Operator approval and
  restart the foreground Worker after sign-out with the same Node.
  Verify interrupted local writes, the private-CA path and ordinary TLS.
  On a standard-user Windows 11 logon, a disposable private-CA Server accepted
  approval resumed after interruption and both foreground starts under the same
  Node. Sign-out and sign-in, and a complete session using public roots,
  remain unverified.

## 2. Complete a Task from an authorized native Codex seat

- [ ] 2.1 In a standard-user logon, verify live identity with a read-only
  observer before enabling Member commands. Record the identity source and
  lifetime. Test an A→B thread switch in the same PID, late A signal,
  adjacent pane, and relogon. Reject a live pipe from a different logon
  of the same account and a live pipe belonging to another user. If an
  identity-only hook is needed, verify its minimal payload and normal Codex
  approval. Stop stage 2 if the
  evidence cannot distinguish any of these cases.

  **Stopped at the same-PID switch.** On Windows 11 with Herdr 0.9.5 and
  Codex CLI 0.179.0, `/new` switched from A to B without changing the pane,
  process identity, or Herdr pane revision. Herdr exposed no thread ID, and
  the normally approved `SessionStart` hook still identified A before any
  prompt in B. The trial made zero model calls. The remaining identity
  cases were not completed. Resume only after a pre-input switch signal or a
  read-only query for the current thread in the running Codex TUI is
  available. [Codex issue #52907](https://github.com/openai/codex/issues/52907)

- [ ] 2.2 Add Windows Herdr named pipe observations with same-logon
  verification and preserve existing Member authorization. Test that the
  manual Worker only advertises connection generation and observations and
  that the Server defers with Worker incompatibility before reserve.
  Exercise missing capabilities, old Windows CLI, and old coordinator
  within the normal compatibility window. Assert no unsupported mutation
  or fallback. Verify existing macOS and Linux Delivery still works.

  The raw Herdr pipe answered a read across two logons of the same account.
  Exercise Azami's same-logon check against that live pipe and a live pipe
  owned by a different user. Azami's rejection was untested in the trial.

- [ ] 2.3 Start with an empty standard-user Windows profile, enroll with
  approval, and use a coordinator in a separate terminal to seat the Member
  and create a Task. List it and write a Result in the Windows seat, then
  read and close it from the coordinator. Verify no Receipt or Receipt hook
  is used. Document this path in getting started and operations.

## 3. Publish the manual workflow through WinGet

Hold Windows WinGet publication until stage 2 passes and the installable
build completes the manual Member workflow.

- [ ] 3.1 Build, optionally sign, and attest the final Windows ZIP in the
  authorized platform-check candidate job. Before either tag, record the
  source SHA, workflow run, final digest, provenance, and Authenticode
  decision. Verify local-manifest install and upgrade under a standard account
  using the retained ZIP.
- [ ] 3.2 Bind the approved run and digest to the annotated tag. Verify the
  tag workflow rejects a mismatched run, commit, version, ZIP or attestation
  before upload and publishes the retained Windows ZIP unchanged. Document
  Windows verification against the signer and tagged commit. Verify the
  existing macOS and Linux verification against the tag ref.
- [ ] 3.3 Exercise restart, the manual workflow and uninstall on an
  installed Windows build. Submit the WinGet manifest for the verified
  stable ZIP after publication. Verify macOS Homebrew and Linux mise from
  the same release, retain Linuxbrew tap behavior, and test that WinGet
  catalog delay or rejection leaves both channels available.
