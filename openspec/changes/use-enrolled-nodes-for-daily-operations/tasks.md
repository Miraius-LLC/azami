## 1. Verify the authorization boundary

- [x] 1.1 Review the exact native Windows caller proof and protected enrollment administration requests. Preserve seated access to retained Teams without creator provenance and identify the existing continuity checks that support same-seat reconnect.
## 2. Cover one registration and daily operations

- [ ] 2.1 Make `azami node add SERVER` the single registration entry. Verify private-CA enrollment with system trust and rejection of an untrusted Server. Verify removal of CA import, export and the provisional CA option. Verify explicit replacement with `--replace`, plain setup without a request, rejection of `login`, `--with-worker` and `worker join`, and removal of legacy Client selection, storage and resume. Verify that one approval configures login startup on the same Node on Windows and Unix. Verify that local deletion removes both startup and the selected credential.
- [x] 2.2 Add the enrolled Node read with current Node/window verification and persisted creation provenance. Reuse CLI and Picker display. Exercise name and ID lookups, exact empty/denied results, and cursor reuse across two Nodes at the same origin. Include a retained Team with no creator provenance and a Team whose coordinator has moved.
- [x] 2.3 With an isolated server and no Client credential, create a Team, list and show it from another verified local window, list its eligible local targets, and add, move, and remove members from the coordinator seat, including adding a seat on a different enrolled Node with one `azami member add` invocation. Exercise routine Task operations, rename, and close, including refusal with open work. Test exact Command ID replay and ensure ordinary Members and unseated windows cannot perform coordinator writes.

- [ ] 2.4 On Windows MSVC, use the installed Herdr workflow with a disposable registered Worker and a verified unseated caller to create and manage a first Team. Exercise an unlabeled target, an unrelated peer or logon, a changed generation or foreground, an occupied target, and a Member-only caller. Preserve the Unix workflows.

## 3. Retire remote Operator authority

- [x] 3.2 Restore a coordinator with `member move MEMBER --team TEAM` from a verified enrolled window by omitting the destination pane. Test a live or unobservable source, a changed placement, a foreign caller, and read-only lookup using only the original `--command-id` for reconciliation. Use one invocation for a coordinator moving another Member to an explicitly selected pane. Verify retired broadcast destinations, retained announcement reads, same-seat reconnect, and delivery fencing.
- [ ] 3.3 During replacement acceptance, stop the Server and all Nodes before switching. Use matching CLI, Server, and Worker builds with a disposable Ledger. Verify that retained Ledger records can still be read and that current commands reconcile by their original Command IDs.
- [x] 3.4 Record positive and rejected CLI cases, platform coverage, skips, and remaining rollout scope from the candidate verification.
