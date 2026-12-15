# Internal discovery verification

Scope: tasks 1.1–1.3 only. No clap command, static recovery hint or selector
inference is added. The existing RPC messages, stored Events and migrations
are unchanged; the new RPC and capability are additive.

## Executed

- `cargo run --locked -p azami-protocol --example regenerate`: exit 0.
- `cargo test --locked -p azami-protocol --test generated`: exit 0; committed
  bindings match regeneration.
- Storage discovery test: SQLite passes zero, one and multiple matches,
  ended Run exclusion, Node isolation, credential revocation, final binding
  rejection, and unchanged stored history. The PostgreSQL version compiles
  and shares the same contract fixture, but was not executed.
- Server RPC fixture: complete multi-Run results, ended Run exclusion,
  missing/forged bindings and invalid Worker credentials pass. Discovery
  does not return a Member credential header.
- Server observation-change test: generation replacement, session replacement,
  continuity loss and wrong Node during the fenced read all reject.
- Shared client discovery tests: old peers reject before the new RPC is sent;
  complete responses succeed and missing revisions reject.
- Worker discovery tests: absent/duplicate/session-mismatched panes reject before the
  remote read; a final local replacement discards results; deadline and
  revoked-credential failures remain typed without session material.
- Final `mise run check`: exit 0, including formatting, Clippy, nextest,
  generated bindings and documentation tests.

The first focused race test failed because its continuity-loss fixture omitted
the required reason (and initially its boxed representation); both fixture
errors were corrected and the test passed. An initial client/Worker test
invocation repeated the test filter and was rejected by Cargo; the corrected
invocation passed. The first full check failed generated-binding comparison
while RPC ordering was being revised; regeneration and the final full check
passed. A direct workspace Cargo check was rejected by the local command
policy before execution; the repository's required `mise run check` ran.

## Not executed

PostgreSQL execution requires an explicitly disposable database; none was
used. The full check reports the PostgreSQL skip. No live deployment, Worker,
provider configuration or credential store was changed. The future
`member current` workflow and tasks 2–4 remain unimplemented.

## Trust-boundary review follow-up

ADR 0003 promises authenticated Worker/Node and observation checks, not
process-origin authentication within an OS user. The proposal and reference
now explicitly state that the trusted OS user can select another real pane
and discover its seats. Rejection tests describe absent, duplicate or
session-mismatched evidence rather than claiming same-user spoof prevention.

Executed after this clarification:

- `cargo test --locked -p azami-worker discovery`: exit 0, four tests pass.
  The additional fixture observes two real panes and selects the other one;
  matching evidence passes both local checks and returns its seat result.
- `cargo test --locked -p azami-server verified_worker_binding_exchanges_a_member_credential_for_handlers`:
  exit 0. The HTTP fixture uses the same Worker credential to select the
  other observed pane and asserts both of its Run/Member/Role tuples.
- OpenSpec strict validation: exit 0, 37 items pass. `git diff --check`: exit 0.

No runtime behavior or new identity mechanism was added. The full workspace
check was not rerun for this documentation/test clarification; its earlier
result above belongs to the prior implementation. PostgreSQL remains
unexecuted and task 1.2 is unchecked with that outstanding verification named.
No deployed service, real provider session or user configuration was used.

## Disposable PostgreSQL follow-up

At `fd5af6c6`, the CI Nextest PostgreSQL selection matched all 31 expected
ignored cases and all 31 passed in 14.017 seconds on disposable PostgreSQL
19.0. This included `postgres_member_discovery_is_complete_scoped_and_read_only`,
which exercises the same storage contract as SQLite and checks discovery
exchange across isolated schemas. This supplies the missing execution evidence
for task 1.2. Current CLI diagnostic and real seated workflow acceptance
remain open.

The first PostgreSQL pass ran all 31 cases. The wrong-password fixture failed
because the temporary server accepted passwords through trust authentication.
A fresh disposable cluster with SCRAM password authentication on loopback
passed the same full selection with unchanged tests.
