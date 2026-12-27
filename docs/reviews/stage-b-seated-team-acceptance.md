# Acceptance for creating Roles with initial seats

Record date: 2026-12-15.

## Automated acceptance

The smoke fixture for creating Roles with initial seats (Stage B) starts with two occupied original Roles, open Tasks,
and a verified Worker with scripted panes. The PostgreSQL variant
runs the current CLI and server against an empty disposable PostgreSQL
database. It commits four Role-plus-seat additions, renames the panes,
and repeats the original command ID and inputs. The retry must return
the same allocation JSON without appending an Event. An altered intent,
an attempted cross-mode replay, and an ordinary Member replay must fail.
The same fixture verifies continued work and a Result from an added Member,
and reads the allocations and Result after a server restart.

The previous-client case uses an executable built from
`5996a5fe5c70f0c177e4994c4e39f8f95bc7655d`, the revision immediately before
the CLI change adding support for new Roles. Its help must lack the new Role option. Against
the current SQLite fixture server, it must read all six seats and the
added allocations from the coordinator pane, list a Task from the newly
added Member's own pane, and read the matching Result as the coordinator.
This exercises the older executable as a client of a compatible server.
The storage reader boundary is covered separately by the ledger core
contract.

### Reproduce the focused checks

Use the [shared heavy-check queue](../development.md#set-up-and-check-a-checkout).
To reproduce the historical previous-client check, run the following from a
checkout of `83e5c5505405e7eb6a6b86abd2f46c5f97226925` after installing its
toolchain. Build the old CLI into a fresh target directory so Cargo cannot
reuse build products from another revision.

```sh
previous=$(mktemp -d)
mkdir "$previous/source"
git archive 5996a5fe5c70f0c177e4994c4e39f8f95bc7655d |
    tar -xf - -C "$previous/source"
run-heavy-check -- mise exec -- sh -eu -c '
    cd "$1/source"
    export CARGO_TARGET_DIR="$1/build"
    cargo build --locked -p azami --bin azami
' previous "$previous"

export AZAMI_TEST_STAGE_B_PREVIOUS_CLI="$previous/build/debug/azami"
run-heavy-check -- mise exec -- cargo test --locked -p azami --test cli_smoke \
    worker_connection::previous_cli_reads_team_after_role_additions \
    -- --exact --ignored
unset AZAMI_TEST_STAGE_B_PREVIOUS_CLI
```

For PostgreSQL, prepare the empty CLI smoke-test database and the separate storage
fixture database from the [development guide](../development.md#continuous-integration).
Set `AZAMI_TEST_POSTGRES_DISPOSABLE=1`, `AZAMI_TEST_POSTGRES_STAGE_B_URL`
and `AZAMI_TEST_POSTGRES_URL` to the disposable targets. The CLI smoke case
uses the dedicated CLI smoke-test database and the storage case owns its schema in the
storage fixture database.

```sh
run-heavy-check -- mise exec -- cargo test --locked -p azami --test cli_smoke \
    worker_connection::postgres_coordinator_retries_role_additions \
    -- --exact --ignored
run-heavy-check -- mise exec -- cargo test --locked -p azami-storage --lib \
    ledger::core_contract::postgres_ledger_core_roundtrip -- --exact --ignored
```

### Results

Executed on macOS arm64 at `b92e5a9` with this acceptance patch.

| Check | Result |
| --- | --- |
| `postgres_coordinator_retries_stage_b_role_additions` | Passed on PostgreSQL 19.0 over a private Unix socket. After the labels changed, the same command ID returned byte-identical allocation JSON, and the before/after Ledger rows matched. The fixture also passed the intent and authority rejections and restart checks. |
| `previous_cli_reads_team_after_stage_b_role_additions` | Passed against the SQLite fixture server. The old client read six seats and all four new Role/Member/pane allocations, the added Member's own Task, and the single Result with that Member as author. Its archived source has no Git checkout metadata, so its version line reported an unknown build SHA. The archive was built from the pinned revision above. |
| `postgres_ledger_core_roundtrip` and `sqlite_ledger_core_roundtrip` | Passed on both backends. The registry test covers activation before the first Role-addition write, refusal of incompatible reader registration after activation and after retirement/re-registration, and atomic Role addition and retry. |

The [rollback boundary](../adr/0011-seated-run-authority.md#proposed-decision) is
durable Event activation. Before activation the old reader can register.
Compatible startup can activate the version before a Role is added. After
activation a compatible reader must reopen the Ledger, even if all leases
have retired. The storage contract uses a fixture registration that omits
Role-addition support as the incompatible reader.

Focused CLI Clippy and workflow syntax checks passed. The workspace-wide
suite, the complete PostgreSQL suite, and the live Delivery below are
unexecuted. No live Worker, server, or pane was used.

## Seated command authority review

The [authority matrix](../adr/0011-seated-run-authority.md#proposed-decision)
was checked at `df1dc50a5`. The macOS and Linux workspace suites passed
2,042 and 1,976 tests respectively.

| Boundary | Checked evidence |
| --- | --- |
| CLI | `preserves_member_rejection_without_changing_the_credential_scope` and `rejects_a_missing_binding_and_an_unexpected_credential_scope` check that a missing or rejected seat cannot fall back to another credential. |
| Verified caller and selected target | `issued_member_credentials_can_apply_seating_within_the_repository_scope` uses the production credential and repository checks. `team_mutations_reject_a_transferred_coordinator_before_and_after_prepare` fixes the transfer order and checks that both rejections preserve the SQLite history. |
| Read scope and attribution | `sqlite_member_rebind_retains_tasks_and_private_messages` checks that pane inventory omits internal session and binding data. `records_the_verified_coordinator_as_the_end_actor` checks the writer's actor and refuses the stale seat. |
| Commit-time authority | `prepared_coordinator_commands_recheck_authority_at_write` refuses stale SQLite seating, close and follow-on writes after a coordinator transfer and checks both affected histories. |

The dedicated PostgreSQL 19 suite ran 139 cases and passed, including
`postgres_prepared_coordinator_commands_recheck_authority_at_write`.
The Role creation and live Delivery acceptance remain separate.

## One live native Delivery

Pending. The coordinator opens the pane and performs this exercise. Use
an approved compatible server and Worker with a live verified Codex or
Claude Code session and its Azami Receipt hook. Use a Team and Task set
aside for acceptance. The
[acceptance protocol](../experiments/formation/single-host-acceptance.md#fixture-and-recording)
describes what identifiers and evidence to save.

1. From the current coordinator pane, select the fixture Team and use
   `azami --json pane list` to confirm that the new pane has a unique label
   and a verified live session. Choose an unused Role and fresh command IDs.
   Replace the example Team and pane label before running this block.

   ```sh
   team='run:stage-b-acceptance'
   role='native-check'
   label='native-check-pane'
   azami --json team show "$team"
   azami --json member add --team "$team" \
       --new-role "$role@$label" --command-id stage-b-native-seat-1
   ```

2. Copy the returned Member ID and verify it in the new pane with
   `azami --json member show --team "$team"`. From the coordinator pane,
   create exactly one Task for that Member. If the creation response is
   uncertain, inspect the original Task and command before taking any
   further action.

   ```sh
   member='replace-with-returned-member-id'
   azami --json task create --team "$team" --member "$member" \
       --summary 'Native Delivery after creating Roles' \
       --acceptance 'Submit STAGE-B-NATIVE-ONE as the Result for this Task.' \
       --command-id stage-b-native-task-1
   ```

3. Observe one new prompt in the intended session and none in the other
   monitored panes. Record the provider and evidence of native handoff to
   that session. Check `delivery_receipts` for the same Delivery ID in the
   Team output. A Worker `received` Receipt is evidence of confirmed
   handoff. Record an agent-hook `turn_started` Receipt separately if
   present. A Task creation response alone cannot establish either.
   Have the new Member submit the requested Result from the same pane.

   ```sh
   task='task:stage-b-native-task-1'
   azami --json team show "$team"
   azami --json task read --team "$team" --task "$task"
   ```

4. Pass when the intended session alone receives one native prompt, the
   correlated Delivery has handoff evidence, and the Task contains one
   matching Result from the new Member. Record the Team, Role, Member,
   Task, Delivery and Receipt IDs and a redacted account of the native
   path. If the route defers or the outcome is unclear, keep the original
   Task and record the result before attempting any recovery. Once the
   evidence is saved, the coordinator can close the fixture Task with
   `azami task close --team "$team" --task "$task"`.
