# Tasks

## 1. Configuration, protocol, and storage

- [x] 1.1 Load `[worker].display_name` in foreground and managed Worker startup,
  including an existing service with its saved environment and config selection.
  Permit the name field alone to fail validation after TOML decoding. Cover
  a wrong type, a multiline value, the 128-byte boundary with multibyte text,
  and a missing, unreadable, or malformed implicit file. Verify that each
  name error gives one redacted diagnostic and the Worker keeps running.
  Verify rejection of malformed explicit TOML and invalid explicit settings
  other than the name.
- [x] 1.2 Extend the existing handshake and Member status messages with the two
  optional fields. Regenerate and verify protocol bindings. On the actual
  handshake transport, prove that omission preserves a stored name and an
  explicitly empty string clears it.
- [x] 1.3 Add the nullable SQLite and PostgreSQL columns and declare their
  policies in `packages/storage/src/compatibility.rs`. Verify fresh creation
  and additive migration over fixtures with existing registrations and seats.
  Check migration bounds and confirm the previous Server's refusal of the newer
  migration history on an isolated copy.
- [x] 1.4 Publish the generation under the existing locks and release them and
  the Ready reference before optional persistence. Cover origin and current-credential checks,
  revocation, rejected handshakes, unchanged values, and duplicate names.
- [x] 1.5 Hold and fail the optional name write independently. Verify that
  the Worker connects and receives Delivery, and that another Worker's
  heartbeat completes while the write is still pending. Check that the
  optional timeout leaves room for the handshake response and needs no
  background retry.

## 2. Existing authorized seat reads

- [x] 2.1 Add the registration lookup to the authorized seat projection used by
  direct and prepared Member status reads. Cover an offline Worker, absent
  and revoked registrations, unavailable lookup, and denial to an ordinary
  Member and an out-of-scope Operator. Stall the lookup in direct and prepared
  reads and verify the authorized seat IDs return before the existing deadline,
  including with multiple prepared contexts. Check both backends with the
  optional storage cap.
- [x] 2.2 Render the name beside the ID in the existing detail views. Verify
  that JSON preserves existing IDs and omits the optional field when absent.
  Verify that recipient-only output and `--machine` selection keep their
  existing contracts.
- [x] 2.3 Exercise the preceding CLI against the new Server, the new CLI against
  the preceding Server, and Worker connection and Delivery in both versions of
  the mixed Worker/Server pair. Use the actual handshake and status transport,
  including prepared status reads. Verify that an old Worker does not clear a
  name already recorded by the new one.

## 3. Documentation and release acceptance

- [x] 3.1 Update English and Japanese help and CLI output. Document configuration,
  restart, authority, the JSON field, and rollback in the owning guides.
  Explain the service's saved config selection. Show how to clear the name
  explicitly and confirm with `team show` even though deleting the key or
  file leaves the name in place. Explain offline visibility and keeping
  secrets and internal machine names out of the setting. Use synthetic
  machine names in public examples and fixtures.
- [x] 3.2 On a disposable deployment, name an already seated registration by
  restarting its existing Worker with the same credential. Verify that the
  coordinator can identify the intended Member before assigning a Task, that
  Node and seat IDs are unchanged, and that the ordinary Task and Result flow
  still works. Record the evidence and close the v0.0.3 TODO item.

## Verification

- A disposable deployment kept the same Node ID and seat after restarting its
  Worker with a name. The coordinator saw the name before assigning a Task
  and read the Result. Restarting without a name preserved it, while sending
  an empty string cleared it.
- The same fixture exercised the preceding CLI and Worker against the new
  Server and the new CLI and Worker against the preceding Server.
- The SQLite fault fixtures held database locks during the optional name
  write and lookup. The other Worker's heartbeat and authorized ID-only
  status still completed. PostgreSQL's round-trip check counts the name
  query separately and retains the existing statement and transaction
  counts for the base command.
- Both migration fixtures preserved existing registrations and verified
  that the preceding migration history cannot open the upgraded Ledger.
