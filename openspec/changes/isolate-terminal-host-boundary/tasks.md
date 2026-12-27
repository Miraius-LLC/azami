# Tasks

Use the [design](design.md) for the end state and the acceptance
details. Give each numbered item one owner and one branch. Replace
each public contract and its callers together.
Paths indicate the expected ownership of shared edits. Tests listed
below are implementation acceptance checks.

## Remaining implementation order

The implementation baseline for this order is `origin/develop` at
`4b9384db6`. Refresh it before implementation. Keep the landed owned
Codex restart and rebind behavior in each slice. The checkpoints below
supersede the original integration sequence for unfinished work.

| Order | Change to land together | Checks before the next slice |
| --- | --- | --- |
| 1. Isolate the hook entry | Move the optional host hint lookup behind executable composition. Keep the session-only path and existing deadline. Scope this to the hook and optional dependency. | Build with and without the bundled adapter. Exercise both hook paths and verify that an absent hint still reaches the Worker. |
| 2. Apply plugin activation at assembly | Wire the approved install/uninstall surface from the CLI cleanup branch into the single registration decision. Gate Unix and Windows I/O before reading host context or selecting an endpoint. Install and uninstall use the existing managed service lifecycle, including the planned-stop path landed at `b7e2d258f`. Update the Worker status response and the direct CLI consumers in the same slice. | With a bundled adapter, a reachable fixture and old settings, verify no host I/O when uninstalled. Exercise install, override selection, uninstall while subscribed, and restart on Unix and Windows. Confirm the current Worker's report and a working native path. |
| 3. Move Agent checks and prove attempt scoping | Move each remaining Claude or Codex verifier with its caller from the adapter into the Worker. Use raw host evidence and keep verification budgets. Add the late-Receipt cases against the original persisted Bind and admission before changing the target representation. | Run owned and attached launch, hook and reconnect cases. A matching Receipt after target withdrawal settles the original attempt once. Mismatched evidence is rejected on SQLite and PostgreSQL. If a fixture needs the new representation, land it with slice 5. |
| 4. Finish Picker ownership | Move the remaining controller, terminal settings and private manifest entry as one slice. Keep the scoped methods with authorization, write and Command ID lookup in core. Consume the approved `agent create` and `pane list` changes from the CLI cleanup branch and update their callers, manifests and guidance together. | Run real PTY Picker launch, review, write and outcome lookup. Check that core help excludes the private Picker entry and completion, and native launch with the adapter inactive. |
| 5. Cut over the typed target contract | Update Worker publication, protocol and generated bindings, Server gates, Ledger, CLI JSON, diagnostics and skills together. Use the verified kind instead of ID syntax. Keep late Receipt authority from slice 3. Delete stock Codex classifier branches with the retired route after automatic Delivery qualification. Remove superseded contracts and readers in the same slice as each replacement. | On fresh SQLite and PostgreSQL, prove native and host-backed targeting, collision and withdrawal, reconnect, and matching and invalid late Receipts. Run bundled and plugin-free CLI/Worker checks with matching builds. |
| 6. Qualify the release boundary | Turn on the existing workspace vocabulary and build gates after the last slice has cleared the remaining references. Use the existing release procedure with the Server and all Nodes stopped for replacement. | Run the macOS and Windows workspace checks on the exact candidate and both backend suites. Exercise the standalone workflow and the separately enabled plugin workflow. |

Keep tests that exercise a replaced entry with its replacement and
change the fixtures in the same commit. The CLI cleanup owners land
the approved command names. This work consumes those changes and
updates the adapter callers. Each merged slice builds and passes its
applicable checks with matching components.

## Original integration order

The independent baseline is `origin/develop` at `7969851f`. The owned
route baseline is `1fe0c4cd` on the automatic Delivery change, plus its
two terminal fixes once integrated into develop. Verify the landed
behavior against the [automatic Delivery tasks](../archive/2026-12-25-deliver-tasks-to-owned-codex/tasks.md)
before starting work that depends on it. Start those branches from
the integrated develop revision.

| Start condition | Work that can proceed in parallel | Required sequence |
| --- | --- | --- |
| Current develop | 1.1 setup presentation and 1.2 declared skill preparation | Both preserve the existing setup and packaged role guidance. |
| Integrated A2, including the terminal fixes | 2.1 owned route bridge and 4.1 picker services once 1.2 is integrated | Coordinate the bounded executable wiring with A2 and land 2.1 first if their entry edits intersect. |
| 2.1 landed | 2.2 Unix then 2.3 Windows extraction. 4.2 service plan work can proceed alongside them after the managed-child status shape is agreed. | 2.2 → 2.3 → 2.4 Claude → 3.1 observation composition. Use that order to avoid competing edits to the Worker host and observation modules. |
| 3.1 landed | 3.2 native CLI proof, and 4.3 setup activation if 1.1, 1.2, 4.1 and 4.2 are complete | 3.2 and 4.1 → 3.3 initial seating and target list → 3.4 seated CLI operations. 4.4 follows 4.3. |
| Working replacement paths | 5.1 public transition after 3.4, 4.1 and 4.4. 5.2 optional bundle after 2.4, 3.4, 4.1 and 4.3. | Start 5.1 and 5.2 from their prerequisites. Sequence the shared executable/composition edits. 5.3 follows both and automatic Delivery qualification. |

Start **1.1** first. Its setup UI has its own files and existing
fixtures on develop. Separating how choices are presented from how
they are applied gives the setup contribution a place to land
without waiting for A2 or changing what existing installations do.

## 1. Prepare on current develop

- [x] **1.1 Separate setup presentation from installation.** Split the
  core checklist and optional integration stage inside the existing review
  flow. Feed both from the current component selection and apply code at
  this step. Keep current defaults, existing registration and
  noninteractive effects until 4.3 switches to the approved policy.
  - **Files** `apps/azami/src/setup.rs`,
    `apps/azami/src/setup/terminal.rs`, `apps/azami/tests/setup.rs`.
  - **Needs** Current develop.
  - **Verify** Current bundled setup tests, registration and language
    preferences, cancel before apply, empty optional stage, and parity of
    current selected actions and JSON outcomes.
  - **Shared edits** 4.3 owns the later lifecycle and default-selection
    wiring in the same setup files. Run 1.1 before 4.3.

- [x] **1.2 Prepare declared skill installation and plugin-owned assets.**
  Extend the existing ownership-aware installer to consume a declared
  bundle from the public contract. Keep the dedicated assets under
  `plugins/herdr/skills/`. Leave current activation and role guidance
  in place until 4.3 and 5.1.
  - **Files** `packages/plugin/src/lib.rs`, `apps/cli/src/skills.rs`,
    `apps/cli/src/skills/storage.rs`, `apps/cli/src/skills/tests.rs`,
    `plugins/herdr/skills/` (new).
  - **Needs** Current develop.
  - **Verify** Declared-bundle install and removal on owned files,
    changed-file preservation, collision and retry checks; verify the
    core asset list and revision inventory exclude the plugin bundle.
  - **Shared edits** 4.1 may register another host interface in
    `packages/plugin/src/lib.rs`; integrate its registration after
    this declaration if both touch that file. 4.3 consumes this API
    and 5.2 will package the assets.

## 2. Preserve the owned Delivery boundary and extract runtime code

- [x] **2.1 Complete or confirm the owned route bridge.** Compare landed
  A2 with the design prerequisite before enabling the route. Keep its
  existing verified launch, revocation, negotiated generation, typed
  Bind evidence and Server gate. Close any missing dependency edge
  with the narrow core interface and temporary adapter bridge. Record
  existing coverage when A2 already meets the prerequisite.
  - **Files** `apps/azami/src/owned_worker.rs`,
    `apps/azami/src/owned_mcp.rs`, `apps/azami/src/owned_codex.rs`,
    `apps/worker/src/host.rs`, `apps/worker/src/receipt_host.rs`,
    `apps/azami/tests/owned_codex_lifetime.rs`.
  - **Needs** Integrated A2 and both terminal fixes. Coordinate this
    prerequisite with the A2 team before the owned route is enabled.
  - **Verify** Reuse A2 qualification for exact launch, no input before
    admission, old generation and revocation, and original-identity
    Receipt reconciliation. Verify that the Delivery caller uses core
    evidence and that mixed Nodes retain their supported behavior.
  - **Shared edits** A2 owns these files until integration. 2.2, 3.2 and
    3.4 follow this bridge. 4.2 shares managed-child status only if the
    bridge needs a status integration.

- [x] **2.2 Move Unix owned launch verification into the native owner.**
  Move rendezvous, OS and lifetime verification from the adapter and
  preserve both foreground and managed bundled routes with the existing
  terminal facts.
  - **Files** `plugins/herdr/src/owned.rs`,
    `apps/azami/src/owned_worker.rs`, `apps/azami/src/owned_mcp.rs`,
    `apps/azami/src/main.rs`,
    `apps/azami/tests/worker_connection/owned_observations.rs`.
  - **Needs** 2.1.
  - **Verify** Linux and macOS handshake and tools, wrong peer/image,
    unrelated terminal, PID reuse, EOF, replacement, initial reconnect
    snapshot and relay cancellation using existing bundled fixtures.
  - **Shared edits** 2.3 and 3.2 follow this in the owned modules.
    Coordinate small entry changes in `main.rs` with 4.1 and 4.2.

- [ ] **2.3 Move Windows owned launch verification.** Move the local
  named pipe and process/logon verification out of the adapter and
  keep the existing bundled Windows capabilities.
  - **Files** `apps/azami/src/owned_worker/windows.rs`,
    `apps/azami/src/owned_worker.rs`, `apps/azami/src/owned_codex.rs`,
    `apps/azami/src/owned_mcp.rs`, `apps/azami/src/main.rs`,
    `plugins/herdr/src/windows_foreground.rs`, `packages/plugin/src/worker.rs`,
    `packages/plugin/src/windows_process.rs`.
  - **Needs** 2.2 for common owned entry and relay changes.
  - **Verify** Standard-user interactive Windows with same-account
    different logon, wrong user or process, close during approval and
    generation replacement. Exercise the existing owned route.
    The Windows fixtures verify named-pipe image checks, reply correlation,
    loss during approval, and terminal generation replacement. Separate
    interactive logons and a distinct user still need qualification.
  - **Shared edits** 2.2 changes the common owned files first. 3.2 may
    later qualify a terminal-independent Windows source separately.

- [x] **2.4 Move Claude observation and continuity into the native Worker.**
  Keep terminal queries and guarded actions on the host side and native
  identity, clear/resume and Receipt handling in the Worker.
  - **Files** `apps/worker/src/claude/`, `plugins/herdr/src/observation.rs`,
    `plugins/herdr/src/worker.rs`, `packages/plugin/src/worker.rs`,
    `apps/azami/src/main.rs`, `apps/azami/src/managed_worker.rs`.
  - **Needs** 2.3 and the existing Claude attachment contract.
  - **Verify** Preserve native attachment and clear/resume, repeated
    conversation IDs, compact, delayed hook and Receipt behavior.
    Keep unqualified CLI-only Claude sessions unseated.
  - **Shared edits** 3.1 follows in the Worker host and adapter
    observation files. Keep the picker and setup service interfaces
    from 4.1 and 4.3 out of the native Worker contract.

- [ ] **2.5 Remove Agent verification from the adapter call path.**
  Move remaining Claude and Codex verification to the Worker where
  the evidence is consumed. Replace adapter-initiated verifier calls
  with raw pane, peer and foreground observations. Keep host operations
  in the adapter and preserve the observation's incarnation and deadline.
  - **Verify** Use the existing owned and attached fixtures to check the
    same native approval, refusal, hook and Receipt behavior. Cover
    a stale or mismatched reported process or session. Feed Picker
    eligibility from the Worker view.

## 3. Qualify the independent CLI workflow

- [x] **3.1 Compose independent observations in the Worker.** Assign
  one evidence source per target ID, keep existing adapter IDs and
  publish one ordered view. Preserve CLI targets through an unrelated
  adapter gap or disconnect.
  - **Files** `apps/worker/src/host.rs`, `apps/worker/src/observations.rs`,
    `plugins/herdr/src/observation.rs`,
    `apps/azami/tests/worker_connection/owned_observations.rs`.
  - **Needs** 2.4.
  - **Verify** Initial adapter failure, colliding snapshot and update,
    disconnect and delayed updates and removals in one mixed-source
    fixture, and both sources revalidated after Worker replacement.
    Seat the original CLI target with its unchanged revision while the
    adapter is disconnected.
  - **Shared edits** 3.2 consumes this publisher. 3.3 uses its target
    projection. Keep the Server observation format and Ledger unchanged.

- [ ] **3.2 Qualify the CLI-owned launch and caller on supported OSes.**
  Derive terminal incarnation, foreground and authenticated descendant
  evidence from the native launcher. Integrate the verification with
  the existing private Worker path. Keep the public standalone seating
  entry closed until 3.4.
  - **Files** `apps/azami/src/owned_codex.rs`,
    `apps/azami/src/owned_worker.rs`, `apps/worker/src/observations.rs`,
    `apps/azami/tests/owned_codex_lifetime.rs`.
  - **Needs** 3.1.
  - **Verify** Scripted provider, foreground loss for both roles,
    distinct terminal and launch incarnations, sibling and unrelated
    caller refusal, replacement, late observation, and unavailable
    proof. Qualify Linux and macOS independently. Keep Windows closed
    until the same proof is demonstrated there; preserve 2.3.
  - **Shared edits** 2.2 and 2.3 own the earlier native moves; 3.3 and
    3.4 consume this evidence.

- [ ] **3.3 Resolve self-targets and reuse enrolled Team creation.**
  Implement verified inventory with the self marker and scoped
  vacant targets. Connect enrolled first Team creation to the same
  caller and current target revisions. Check the verified CLI-owned
  coordinator at the existing write boundary. Exercise the path in
  fixtures until 3.4 makes it available with the seated commands.
  - **Files** `apps/cli/src/lib.rs`, `apps/cli/src/formation.rs`,
    `apps/azami/src/main.rs`, `apps/server/src/run_commands.rs`,
    `apps/azami/tests/worker_connection/picker.rs`.
  - **Needs** 3.2 and the shared host entry from 4.1.
  - **Verify** Lead and reviewer obtain IDs from their own JSON before
    seating. Check no Operator credential or approval, wrong
    coordinator target, occupied seat, wrong caller and expired proof.
    Rejections leave no seats, Event or Command range on SQLite or
    PostgreSQL. Verify the existing bundled and Operator paths.
  - **Shared edits** 4.1 shares formation adapters and the executable
    command entry. Order shared edits behind 4.1 or based on its
    integrated entry. 3.4 and 5.1 follow in CLI files.

- [ ] **3.4 Open seated CLI operations and qualify a full round trip.**
  Use the same current caller and placement proof for both roles in
  the existing Prepare, action and response paths. Enable the qualified
  native CLI path with those operations available.
  - The isolated macOS acceptance is
    [owned Codex terminal round trip](../../../apps/azami/tests/owned_codex_terminal_round_trip.rs).
    Run it with a native Codex binary on macOS using
    `AZAMI_TEST_CODEX=/path/to/codex cargo test --locked -p azami --no-default-features --test owned_codex_terminal_round_trip -- --ignored`.
  - **Files** `apps/azami/src/formation_entry.rs`,
    `apps/azami/src/main.rs`, `apps/server/src/workers/formation_entry.rs`,
    `apps/azami/tests/shared_entry_compat.rs`,
    `apps/azami/tests/owned_codex_lifetime.rs`.
  - **Needs** 3.3.
  - **Verify** The complete [CLI round trip](design.md#seat-the-coordinator-through-the-verified-cli),
    plus Message read/write and wait, with no Operator credential or
    model calls. Lose foreground before response and before write for
    both roles. Preserve the two-tool MCP scope and the Server gate
    outcomes on SQLite and PostgreSQL.
  - **Shared edits** Follow the 3.3 entry changes. 4.3 may add a setup
    dispatch entry in `main.rs`; coordinate that registration separately.

## 4. Move bundled integration behavior behind public contracts

- [ ] **4.1 Finish moving picker presentation while preserving command authority.**
  Render, handle keys, select the origin and read shortcuts in
  `plugins/herdr`. These pieces and the private manifest entry have moved.
  Keep the manifest command and its arguments. Executable composition
  dispatches the private entry before clap and owns approval checks at
  popup entry and before connecting to the host. The adapter reports its
  installation registration.
  Expose the scoped Picker operations through `packages/plugin`. The
  executable currently supplies them through the bundled Picker's own
  `Backend` trait. Keep authorization, inventory and preview, writes,
  and lookup by the original Command ID in the product. Managed Claude
  keeps its native launch entry. The executable may supply display helpers
  shared with setup.
  - **Files** `apps/azami/src/composition.rs`, `composition/picker_entry.rs`,
    `composition/seating.rs` and `composition/seating/` under `apps/azami/src/`,
    `plugins/herdr/src/picker/`, `plugins/herdr/popup/herdr-plugin.toml`,
    and `apps/azami/tests/worker_connection/picker.rs`.
  - **Needs** Integrated A2, terminal fixes and 1.2 for shared
    registration. Reuse the current command authority and preserve it until 3.3 introduces the CLI-only
    source.
  - **Verify** Bundled popup launch, preview-confirm scope, stale and
    ambiguous selection rejection, successful seat and Command ID
    lookup. Verify the plugin receives neither credentials nor a
    general command executor. The PTY fixture runs the bundled manifest
    command, and the host fixture checks reconciliation by Command ID.
  - **Shared edits** 1.2 shares public plugin registration. 2.1 and 2.2
    can share executable wiring; use the composition entry for
    registration and integrate those changes in order if required.
    3.3 and 5.1 consume the moved picker operations.

- [ ] **4.2 Apply approved adapter settings in Worker service lifecycle.**
  Move endpoint resolution and probing to the adapter contract.
  Reuse the existing Worker restart and status flow to replace the
  approved definition and manifest, then verify the running child's
  effective configuration. Keep invocation overrides scoped to the
  launch and document the plugin-owned settings for the release.
  - **Files** `apps/azami/src/worker_service.rs`,
    `apps/azami/src/worker_service/systemd.rs`,
    `apps/azami/src/worker_service/tests.rs`,
    `apps/azami/src/managed_worker.rs`, `plugins/herdr/src/worker.rs`.
  - **Needs** 2.1 and the integrated managed-child status shape.
  - **Verify** Same effective endpoint across saved plan, explicit
    config and startup override. Exercise pending with both endpoints
    reachable and the old child still running. Check the approved
    definition and manifest on restart, applied after the new child's
    report, explicit absence on removal, and recovery from an
    incomplete service update on Linux and macOS.
  - **Shared edits** A2 and 2.1 share the managed integration boundary.
    Coordinate any entry changes with 2.2. 4.3 uses this service
    apply path; 5.1 migrates its public settings and guides.

- [ ] **4.3 Apply declared integration setup and skill lifecycle.**
  Wire plugin discovery and a selected contribution into setup. Move
  the detection, manifest, registration diagnostics and link actions
  to Herdr. Apply the dedicated skill through the shared installer.
  Keep the existing core setup and enrollment behavior.
  - **Files** `apps/azami/src/setup.rs`,
    `apps/azami/src/setup/terminal.rs`, `apps/azami/tests/setup.rs`,
    `packages/plugin/src/lib.rs`, `plugins/herdr/src/lib.rs`,
    `locales/en.ftl`, `locales/ja.ftl`.
  - **Needs** 1.1, 1.2, 4.1 and 4.2. Reuse the existing setup recovery
    guidance until 4.4 supplies the focused command family.
  - **Verify** Explicit selection of a new Herdr installation, absent Herdr with no
    optional stage, deselection, explicit disablement preserved,
    and general `--yes` preserving activation. Cover partial
    registration or skill effects and retry, conflicts and removed
    owned files. On disable or removal with a locally edited skill in
    one agent and an unchanged copy in another, verify that setup
    reports the edited conflict and the outcome of the unchanged copy.
    Confirm the core Worker can run without an adapter.
  - **Shared edits** 1.1 owns the earlier setup UI split; 1.2 and 4.1
    share public registration. 4.4 consumes the same operation
    implementation. Align CLI diagnostic edits with 5.1.

- [ ] **4.4 Use the approved top-level plugin command family.**
  Use `plugin install` (`add`, `update`) and `plugin uninstall`
  (`remove`) and the same installation path as explicit setup.
  Stop active host I/O at deactivation through the existing Worker
  stop and restart path.
  - **Files** `apps/cli/src/lib.rs`, `apps/azami/src/main.rs`,
    `apps/azami/src/setup.rs`, `apps/azami/tests/setup.rs`,
    `locales/en.ftl`, `locales/ja.ftl`.
  - **Needs** 4.3.
  - **Verify** Named operation affects only the selected integration
    and skill. General setup after uninstall leaves it inactive.
    Explicit install reuses a matching registration; uninstall and retry
    preserve edits and unrelated core components. Repeat the mixed
    edited/unchanged agent case from 4.3 and verify that the command
    identifies any unchanged copy still present after the conflict.
    Keep core skill removal's existing all-target preflight. Check
    diagnostics and completion commands.
  - **Shared edits** 3.3, 3.4 and 5.1 share executable dispatch.
    Integrate narrowly and land 4.4 before the public migration in 5.1.

## 5. Cut over public surfaces and qualify the release boundary

- [ ] Change the serialized Claude binding only at a fresh-Ledger cutover with matching Worker and Server builds. Until then, keep the persisted and wire bytes identical.

- [ ] **5.1 Cut over public surfaces on a fresh Ledger.**
  Ship `azami pane list` with neutral JSON. Remove `azami target list`
  and the previous JSON, use neutral target and terminal identity on the Rust
  and wire contracts, and update generated bindings. Move current
  Herdr guidance to the plugin and remove the unused Delivery setting.
  Preserve inventory visibility, target eligibility, Command ID
  lookup, reconnect refusal and Receipt scoping.
  Remove each old RPC, wire or database reader, CLI alias and
  older-client branch in the same change as its replacement.
  Replace prefix-based authority and routing checks with the
  Worker-verified target kind. Normalize aliases at the adapter.
  Delete stock Codex classification branches in Server and storage
  with the stock route. Preserve late Receipt authority through
  recorded Bind and admission, independent of the current target.
  - **Files** `apps/cli/src/lib.rs`, `apps/cli/src/formation.rs`,
    `apps/cli/src/failure.rs`, `apps/azami/src/main.rs`,
    `locales/en.ftl`, `locales/ja.ftl`, `apps/cli/assets/skills/`,
    `apps/cli/assets/skill-revisions.txt`, `docs/getting-started.md`,
    `docs/conventions/cli.md`, `docs/worker-service.md`,
    `docs/worker-service-linux.md`, `plugins/herdr/` docs.
  - **Needs** 3.4, 4.1 and 4.4.
  - **Verify** Test target selection and rejection, reconnect and
    Receipt proofs on SQLite and PostgreSQL with matching builds.
    Cover a native-looking adapter ID and a valid late Receipt after
    target withdrawal, plus a mismatched admission refusal.
    Verify the new CLI/JSON and diagnostics and regenerate the core
    skill inventory.
  - **Shared edits** 3.3 and 4.4 establish the earlier command surface.
    Sequence the executable/composition edits with 5.2.

- [ ] **5.2 Make the bundled adapter optional in the product build.**
  Put the concrete dependency and registration in one composition
  boundary, including the optional hook target hint and the Windows
  and Unix launch wiring. Keep the default bundled release and its assets, including
  the integration-owned skill. Produce a core CLI build without the
  adapter and its assets.
  Resolve explicit activation at assembly before resolving endpoints,
  reading host context or performing host I/O. Reuse the local Worker
  response for facts it already holds.
  - **Files** `apps/azami/Cargo.toml`, `apps/azami/src/main.rs` and
    its composition module (new if needed), `Cargo.lock`,
    `plugins/herdr/Cargo.toml`, `.github/workflows/release.yml`.
  - **Needs** 2.4, 3.4, 4.1 and 4.3. Sequence shared wiring with 4.4
    and 5.1.
  - **Verify** Default build and package retain the bundled picker,
    setup and skill. Build the product with
    `cargo build --locked -p azami --no-default-features`. Confirm the
    resolved graph and packaged assets exclude Herdr and run the
    qualified CLI workflow and session-start hook from the built entry
    point. The hook hint wiring can land before the remaining UI moves.
    On Windows and Unix, cover a disabled plugin with valid overrides,
    saved settings and a listening fake host that sees no calls.
    Cover uninstall with an active subscription followed by restart,
    leaving the bundled adapter and old endpoint present. Verify
    no host subprocess, connection or subscription and confirm the
    new Worker reports absence.
    On Windows, cover a scheduled Worker, a manually started Worker,
    and retention of registration when the stop cannot be verified.
  - **Shared edits** 4.1 and 4.3 introduce registrations consumed here.
    5.3 enables the permanent gate.

- [ ] **5.3 Enforce release acceptance.**
  Make the single composition exception,
  plugin-free product build and bundled regression checks part of
  the existing workspace checks. Keep stock Codex retirement subject
  to automatic Delivery qualification.
  - **Files** `xtask/src/main.rs` and command-surface checks,
    `.github/workflows/platform-check.yml`, `apps/azami/src/main.rs`
    and composition, `apps/cli/src/lib.rs`,
    `docs/operations/upgrade-v0-0-3.md`.
  - **Needs** 5.1, 5.2 and qualification under the automatic Delivery
    change before completing the stock retirement and release gates.
  - **Verify** Fresh installations on both bundled and
    plugin-excluded builds, the full standalone CLI round trip,
    rejection of branded core vocabulary outside composition, and
    retained bundled Delivery/Receipt behavior. Run workspace and
    platform checks and retain the two-backend Ledger evidence.
    Stop the Server and all Nodes for the cutover and start matching
    binaries together.
  - **Shared edits** 5.1 and 5.2 must land first. Coordinate release
    workflow and upgrade edits with the automatic Delivery cutover.

## 6. Resolve the same window in the Worker, CLI, and picker

- [x] Exercise discovery with each observation source arriving first.
- [x] Preserve adopted identities with and without seats, including across Worker replacement.
- [x] Resolve the CLI and picker source through the Worker and report a missing observation directly.
- [x] Compare the added local lookup cost at the same CLI entry point.
