## 1. Verify the authorization boundary

- [ ] 1.1 Review the exact native Windows caller proof and protected enrollment administration requests. Preserve seated access to retained Teams without creator provenance and identify the existing continuity checks that support same-seat reconnect.
- [x] 1.2 Check the current event envelope and directory representation for follow-on creator provenance. Keep old rows replayable and present any event or migration change before implementing it. Check existing experiment records before changing the directory query.

## 2. Cover one registration and daily operations

- [ ] 2.1 Make `azami setup --server SERVER` the single registration entry. Verify explicit replacement with `--replace`, plain setup without a request, rejection of `login`, `--with-worker` and `worker join`, and removal of legacy Client selection, storage and resume. Verify one approval and Worker restart on the same Node on Windows and Unix.
- [ ] 2.2 Add the enrolled Node read with current Node/window verification and persisted creation provenance. Reuse CLI and Picker display. Exercise name and ID lookups, exact empty/denied results, and cursor reuse across two Nodes at the same origin. Include a retained Team with no creator provenance and a Team whose coordinator has moved.
- [ ] 2.3 With an isolated server and no Client credential, create a Team, list and show it from another verified local window, list its eligible local targets, and add, move, and remove members from the coordinator seat, including adding a seat on a different enrolled Node with one `azami member add` invocation. Exercise routine Task operations, rename, and close, including refusal with open work. Test exact Command ID replay and ensure ordinary Members and unseated windows cannot perform coordinator writes.

- [ ] 2.4 On native Windows MSVC, start a disposable registered Worker, launch unseated Codex, and use the verified CLI caller and exact local target to create and manage a first Team. Include a target with no label, an unrelated peer, a changed Worker generation or foreground, an occupied target, and use of the Member-only tool channel as negative cases. Preserve existing Linux and macOS workflows.

## 3. Retire remote Operator authority

- [ ] 3.1 Keep the protected Server administration path and its deployment checks. Delete public approval, approval-state inspection, administrative cancellation, and revocation RPCs and HTTP routes. Regenerate bindings and verify that the former addresses are unregistered and cause no Ledger effects. Test local approval, requester proof checks, and reuse of an active Worker credential after restart.
- [ ] 3.2 Add protected `server admin announce` and `recover-coordinator` with their reviewed conditions and read-only lookup. Verify announcement without a sender seat and review invalidation on changed recipients. Verify recovery to an explicitly selected registered window after the previous Node disappears. Refuse a changed or occupied replacement, a still-current old binding, or a remote request. Remove public Operator announcement and rebind, including preview, lookup, CLI flags and shared-entry dispatch. Verify seated `--all` and exact same-seat reconnect and fencing.
- [ ] 3.3 Remove obsolete commands, options, aliases, hidden commands, Operator credential readers, and earlier-version dispatch. Update ADR 0003, release instructions, help, skills, recovery guidance, and configuration examples. Use matched CLI, Server and Worker builds and disposable storage for acceptance. Verify retained Ledger reads and current Command ID reconciliation.
- [ ] 3.4 Run strict OpenSpec validation and one `mise run check`. Report positive and rejected CLI cases, platform coverage, and remaining rollout scope.
