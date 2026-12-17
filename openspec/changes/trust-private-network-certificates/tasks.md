# Tasks

Assign each row to one Member. Agree on the wire contract before relying
on it across branches. Start independent installer and trust work in
parallel. Treat the merge order as independently verifiable changes on
develop.

| Merge order | Work unit and ownership | Dependencies and parallel work | Acceptance before merge | Migration |
| --- | --- | --- | --- | --- |
| 1 | **Protocol and shared client.** Own the protocol, generated bindings, shared-client types and typed errors for Start, preview, approval, polling and one Complete. | Start first. Other Members can draft adapters and fixtures against the agreed contract. | Verify regenerated bindings, stable existing wire tags, and typed diagnostics against older Servers. The contract alone advertises no capability. | None. |
| 2 | **Provisioned private CA.** Own exact-origin trust export, import and resolver wiring for existing Worker pairing. | Independent of 1 and can land earlier. | Join with a legacy input and provisioned CA, then reconnect as the same Node. Refuse wrong CA, endpoint identity or port before sending a credential. | None. Imported public trust stays local. |
| 3 | **Server registry and Complete.** Own storage, admission, credential provenance, durable attempts, Complete, and the restore/reset boundary. | Depends on 1. Can proceed alongside 2, 4 and 5 once 1 is agreed. | Exercise the [state table](design.md#durable-state-transitions) on SQLite and PostgreSQL, including budgets, expiry and revocation, competing candidates, lost responses, combined atomicity, and restored-registry rejection. Existing credentials and legacy enrollment still work. | One registry migration per backend, owned by this unit. See policy below. |
| 4 | **Terminal registration and approval.** Own CLI login, interactive Worker join and approve, protected staging, effective-origin selection and resume. | Build with fixtures from 1 while 3 is in progress. Merge after integration with 3; use 2 for private CA acceptance. | Exercise live phrase and canonical origin selection. Prove the resolver selects each candidate after activation; reject an environment override, shadowing keyring entry, wrong origin or failed save before Complete. Verify single and combined enrollment, lost replies, resume and local promotion. | None. Reuse the existing local stores. |
| 5 | **Thin setup.** Own component orchestration and diagnostics. Existing installers retain ownership of their operations. | Local component setup can land independently. The optional registration handoff uses the CLI flow from 4 and lands after it. | Exercise the [setup spec](specs/local-machine-setup/spec.md) with preinstalled components, an optional failure, independent repair, grouped TTY checklist with checked defaults, keyboard toggling, final review and cancellation before submission, no-TTY refusal even in CI, `--yes` and `-y` with and without `--agent`, component-specific consent, interactive language selection and confirmed persistence, unchanged settings for --lang and --yes, and locale-independent JSON, same-build no-write repeats, and a package upgrade. Verify the optional registration handoff for each scope choice, an already registered role, skipping, failure and standalone retry, and command guidance without enrollment in non-interactive mode. Registration works with the individual installers. | None. No setup database or state file. |
| 6 | **Release N interoperability and default switch.** Own the interactive default, compatibility fixtures, and release guidance. Retain legacy issue and redemption. | Prepare fixtures and guidance in parallel. Merge the default switch after 1–5. Retire old inputs in a separate N+1 change. | Exercise an older CLI with legacy input and the current CLI with both legacy input and code approval. Verify capability absence is distinct from TLS or approval failure. Run install then register on verified origins, and check that Task, Message, reconnect and restart keep their existing paths when enrollment is unavailable. | None. |

## Provisioned private CA

- [x] Verify export, import, and existing Worker pairing on a private HTTPS
  origin. Verify restart keeps the same Node, and that the wrong CA,
  endpoint identity, port, or certificate validity prevents enrollment.

## Migration policy for the registry unit

At planning time both this branch and `origin/develop` end at SQLite
`0017` and PostgreSQL `0013`. The next numbers would be `0018` and
`0014`. These are illustrative. Assign the next number in each backend
after updating to the actual integration base. Verify both histories are
contiguous and preserve shipped numbers. Migration versions remain
independent of Event payload versions.

Plan an explicit migration for existing Ledgers on both backends because
registry initialization must account for existing Worker credential
digests before enforcing cross-source uniqueness. Declare the policy in
`packages/storage/src/compatibility.rs`. Fresh startup creates the empty
registry with its normal migrations. For an existing Ledger follow the
[backup and writer-fencing procedure](../../../docs/operations/server.md#startup-migrations)
and apply `azami server migrate`. Verify startup refusal before the
explicit migration, startup and restart afterward, preservation of
existing Events and Worker authorization, and transactional rejection of
conflicting digests. Justify any later change to startup migration using
the actual SQL.

- [x] Verify unit 1 with regenerated bindings, legacy wire fixtures,
  capability negotiation, and the workspace check.
- [x] Verify unit 4 against the shared-client contract with a fake registry.
- [x] Exercise the short-code CLI over private TLS with an imported CA and
  a contract fixture. Verify the anonymous handshake and the subsequent RPCs
  use the same exact-origin trust, including the port.
- [x] Exercise the short-code CLI against the reviewed SQLite registry with
  an explicitly configured enrollment code key and a private CA. Worker-only
  registration passed using the standard executable. Operator-only and
  combined registration passed using the protected-file path with a
  disposable keyring fixture.
- [ ] Exercise Operator registration with an accessible native keyring.
- [x] Verify unit 3 with the SQLite and PostgreSQL registry contracts,
  migration backfill, protected recovery mode, and Server RPC fixtures.
- [ ] Verify the remaining work units with their focused checks.
- [ ] Before shipping N, run strict OpenSpec validation and workspace
  verification with disposable PostgreSQL. Test planned replacement and
  backup restore separately against the
  [enrollment recovery gate](specs/central-server-deployment/spec.md#requirement-close-enrollment-authority-during-backup-recovery).
