# Tasks

## 1. Configuration, protocol, and storage

- [ ] 1.1 Load `[worker].display_name` in foreground and managed Worker startup,
  including an existing service with no explicit deployment config. Validate
  the value, distinguish absence from explicit clear, and use a redacted
  diagnostic for malformed input.
- [ ] 1.2 Extend the existing handshake and Member status messages with the two
  optional fields. Regenerate and verify protocol bindings.
- [ ] 1.3 Add the nullable SQLite and PostgreSQL columns and declare their
  policies in `packages/storage/src/compatibility.rs`. Verify fresh creation
  and additive migration over fixtures with existing registrations and seats.
  Check migration bounds and confirm the previous Server's refusal of the newer
  migration history on an isolated copy.
- [ ] 1.4 Persist or clear the name on a valid Worker handshake using its current
  credential and origin. Cover absent, repeated, invalid, and explicitly empty
  values, duplicate names, and rejected, stale, or revoked credentials. Verify
  that an unavailable name write does not reject an otherwise valid Worker.

## 2. Existing authorized seat reads

- [ ] 2.1 Add the registration lookup to the authorized seat projection used by
  direct and prepared Member status reads. Cover an offline Worker, absent
  and revoked registrations, unavailable lookup, and denial to an ordinary
  Member and an out-of-scope Operator.
- [ ] 2.2 Render the name beside the ID in the existing detail views. Verify
  that JSON preserves existing IDs and omits the optional field when absent.
  Verify that recipient-only output and `--machine` selection keep their
  existing contracts.
- [ ] 2.3 Exercise the preceding CLI against the new Server, the new CLI against
  the preceding Server, and Worker connection and Delivery in both versions of
  the mixed Worker/Server pair. Use the actual handshake and status transport,
  including prepared status reads. Verify that an old Worker does not clear a
  name already recorded by the new one.

## 3. Documentation and release acceptance

- [ ] 3.1 Update English and Japanese help and CLI output. Document configuration,
  restart, clearing the name, authority, the JSON field, and rollback in the
  owning guides. Use synthetic machine names in public examples and fixtures.
- [ ] 3.2 On a disposable deployment, name an already seated registration by
  restarting its existing Worker with the same credential. Verify that the
  coordinator can identify the intended Member before assigning a Task, that
  Node and seat IDs are unchanged, and that the ordinary Task and Result flow
  still works. Record the evidence and close the v0.0.3 TODO item.
