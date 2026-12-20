# Keyring 4 acceptance

Verified against development build `3758357f` with synthetic credentials.

## Linux

- **2.1, native Client storage.** A private D-Bus session ran GNOME Keyring
  with an isolated home and an unlocked temporary collection. The config
  fixture saved the old origin, confirmed the new origin had no entry,
  saved it, and read both from a child process without an explicit token.
  The child process also replaced the new item. With the default collection
  locked, `azami operator save` reported an unconfirmed write (exit 78)
  and did not persist a fallback credential.
- **2.2, headless Client storage.** The config fixture passed in sessions
  with no bus and with a private bus without Secret Service. In each
  session it confirmed mode `0700` for the directory, mode `0600` for
  the files, and readback from a new process. The Worker joined a
  disposable loopback Server from a headless Ubuntu 26.04 guest. The real systemd
  user service connected with the enrolled Node before and after
  `azami worker restart`, with no inherited Operator token. After a guest
  reboot and login, a fresh Server process reopened the disposable Ledger
  and the already installed unit connected with the same Node.
- **2.3, cutover and retry.** The pre-join diagnostic, definitive rejection
  of a stale credential, and unsafe-file and symlink checks passed. A
  separate rehearsal used two loopback Servers and independent Ledger
  and Worker state. Fresh pairing enrolled a new Node while the old
  deployment and enrollment remained usable. The new Worker reconnected
  with the same Node after a temporary Server outage.
- **2.4, Operator and workspace checks.** The rehearsal rejected the old
  explicit token at the new origin and accepted the new token on an
  authenticated read before pairing. The queued workspace check passed
  (1,314 tests, 72 skipped). Generated third-party notices matched.

## macOS

The native Client round trip, locked Keychain, and managed Worker join,
restart and cutover were not run. The native fixture selects a temporary
default Keychain in a disposable hosted runner, and this verification
had no such macOS environment. The usual user's Keychain, preferences,
and prompts were left alone. The locked dependency graph resolves the
macOS Keychain backend.
