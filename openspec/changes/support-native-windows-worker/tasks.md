# Tasks

## 1. Enroll and restart the foreground Worker

- [ ] 1.1 Add the Windows Credential Manager Worker store and protected
  LocalAppData files at the existing configuration boundaries. Verify the
  supported filesystem, permissions, atomic replacement, and recoverable
  enrollment across the file and credential stores.
- [ ] 1.2 Enable the existing approved-code join with hidden input, pinned
  origin trust and normal TLS name validation. Verify typed outcomes for
  cancellation, interrupted writes, wrong origin, and unusable state.
- [ ] 1.3 On standard-user Windows 11 x64, enroll with an Operator approval
  and restart the foreground Worker after sign-out with the same Node.
  Verify the private-CA and normal TLS paths.

## 2. Complete a Task from an authorized native Codex seat

- [ ] 2.1 Add Windows Herdr named pipe observations and verify the endpoint
  and process against the current Windows logon. Verify a supported live
  Codex session signal correlated with the pane process before enabling
  Member operations. Cover a different user and a second logon, pane
  replacement, stale evidence and ambiguous selection.
- [ ] 2.2 Use the existing Member preparation and authorization path.
  Advertise observation independently of automatic input. Verify that a
  compatible mixed-version peer and a refused offer preserve the manual
  path, and that Unix delivery still works.
- [ ] 2.3 From the Windows seat, list a real Task and write a Result, then
  read and close it from the coordinator. Check that this flow does not
  produce a Delivery Receipt, and document the manual workflow in the
  existing getting-started and operations guides.

## 3. Publish the manual workflow through WinGet

- [ ] 3.1 Add the Windows MSVC ZIP, requirements for the candidate, checksum
  and attestation to the existing shared release workflow. Keep the package
  manifest validated against the final archive path and hash.
- [ ] 3.2 Verify portable install, upgrade, restart and uninstall on a
  standard Windows account. Repeat the manual workflow from the installed
  binary, verify current catalog requirements, and record the signing
  decision with evidence before the first public WinGet publication.
- [ ] 3.3 Publish one supported entry per OS. Verify Homebrew and explicit
  mise GitHub backend installation and upgrade against assets from the
  same release as WinGet. Document the change for prior Linux Homebrew users.

## 4. Enable conditional automatic Delivery

- [ ] 4.1 Resolve the upstream contract in the design. Demonstrate against
  an already running TUI that the supported route validates the intended
  process and live thread at input, including an in-process thread change.
  Keep automatic input disabled until this verification succeeds.
- [ ] 4.2 Wire the verified route into the existing Delivery permit and
  recovery flow. Test lease expiry during suspend, a stale delivery target,
  and a lost confirmation after possible input. Verify no automatic resend
  or alternate route in the indeterminate case.
- [ ] 4.3 Add same-logon Receipt IPC, correlate the provider event with the
  admitted Delivery, and persist the queue in protected LocalAppData. Verify
  disconnect/restart recovery, ACK, and one recorded Receipt.
- [ ] 4.4 Test an installed Windows Receipt hook across WinGet upgrade
  without rerunning hook installation. Verify a real Task-to-Receipt and
  Result-to-close workflow before enabling Windows automatic input in a
  release.
