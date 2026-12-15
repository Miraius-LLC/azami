# Tasks

## 1. Connect the picker to Formation Runs

- [x] 1.1 Wire one Herdr manifest action to a centered popup. Read the invoking context, restore focus, handle another active modal, and document a user-chosen unused key.
- [x] 1.2 Connect the live popup to the shared client and resolved configuration. Show ready, identity pending, stale and unavailable observations.
  - [x] 1.2.1 Open the picker through the shared client and exercise the projection at the picker boundary with fixture responses. Keep Role order, pane and session identity, and revision checks in the view.
  - [ ] 1.2.2 Verify refresh and stale placement rejection in the native popup. Carry binding revisions for selected panes and require renewed confirmation after a relevant change.
- [ ] 1.3 Accept one explicit Formation TOML and the required Team name. Under the existing Operator authority, submit one create request with all confirmed initial seats after review. Verify no partial effect, verified authority, policy restrictions, and recovery by original Team ID and Command ID after an uncertain response.
- [ ] 1.4 Require one owner-only record with original server, authority, IDs and complete secret-free replay input to be durable before dispatch. Test zero create requests when the record write fails, intent cannot be safely saved, or the slot is occupied. Keep mismatched-authority and inconclusive-read checks. Close and reopen just after saving before dispatch, after dispatch before commit, and after commit with the reply lost. Verify manual retry with the original IDs and exact input yields one Team in each case with valid input and authority, even when the original TOML is edited. Reopening the popup must not dispatch creation automatically.
  - [x] 1.4.1 Save a single private record without overwriting a previous attempt and restore the exact draft after reopening against fixtures. Keep the live send path closed until named creation is wired.
- [ ] 1.5 Test committed-result lookup before live validation. Withhold the reply after commit, change the observation and reuse the former name on another Team, then verify the original Command ID returns its result. Test that a definitive name conflict preserves the form and seating and a definitive stale rejection preserves unaffected choices. Edits require renewed confirmation.

## 2. Implement keyboard selection and confirmation

- [ ] 2.1 Preserve the Picker draft when switching tabs and implement the live role selection, review, confirmation and cancellation flow.
  - [x] 2.1.1 Exercise the draft and its English and Japanese display through a fixture client. Verify cyclic Role selection, focus changes, confirmation, discard, and that internal identifiers stay out of the display.
  - [ ] 2.1.2 Connect keyboard input and redraw to the server-backed draft. Check Role order, duplicate targets, confirmation focus and unchanged state on Escape before submission.
- [ ] 2.2 Check switching among Picker, Teams and Settings with a draft in progress. Verify that only explicit creation confirmation submits a write.
  - [x] 2.2.1 Check tab switching, review and cancellation with a draft in progress, including the unavailable named-create action.

## 3. Render and localize the picker

- [ ] 3.1 Use the typed Team directory and status reads. Verify authoritative names, pagination, detail fetched only for the selected ID, authorization, and the distinct empty and unavailable states.
- [ ] 3.2 Render English and Japanese controls and actionable failures through the shared catalog. Verify display preference precedence, fallback and narrow layouts.
- [x] 3.3 Reuse public configuration resolution for endpoint, language, mode and correction locations. Verify credentials never render and Settings changes no files or Herdr configuration. Document the unused-key guidance and put Auto Title in a separate coexistence note.

## 3A. Connect shared creation to the initial coordinator notice

After named create and the Team Message notification path are integrated:

- [ ] 3A.1 Add the initial coordinator notice to the shared Server create transaction, including stable Delivery ID and placement epoch. Reuse the bounded notice scanner, reservations, admission and Receipt path. Cover rollback, capacity skip, no initial seat, create replay, Server crash after commit before reservation, competing scans, expired Worker generations and restored backups.
- [ ] 3A.2 Render the original Team and roster in English and Japanese and return current notice evidence through CLI create and authorized Team detail. Update confirmation, CLI help and first-install guidance. Test large rosters, multiple Team seats, the emitted commands with the integrated CLI, and unavailable authorization without credential discovery or a write.
- [ ] 3A.3 Exercise Codex and Claude fixtures with both create entry points. Cover a busy turn, transient disconnect, definitive non-submission, missing Receipt, lost reply after provider input, coordinator move or replacement, and no fallback typing. Count the committed Team, registered notice, and provider inputs separately. Gate release on the integrated native smoke check.

## 4. Verify native integration

- [ ] 4.1 Keep the existing fixtures and add coverage for creation confirmation, cancellation, stale bindings, authorization boundaries, unknown outcomes and read-only tabs. Verify recovery commands against the current parser.
- [ ] 4.2 Run an isolated native Herdr smoke check for action launch, tab navigation, busy popup, focus restoration, key choice and unchanged pane labels. Verify the matched v0.0.3 release and Team naming prerequisite.
  - [x] 4.2.1 Verify keyless launch, the three tabs, busy popup, focus restoration and reopening with a saved record in a disposable named Herdr session against a read fixture.
- [ ] 4.3 If measuring latency, preregister action-to-frame, key-to-frame or observation refresh timing as appropriate and record conditions, results and any adoption decision according to the experiment contract.
- [ ] 4.4 Publish one first-install guide outside the popup with the verified Herdr version, pinned manifest source and install command, qualified keyless launch, existing Operator and Worker setup, and sample TOML. Follow it end to end in an isolated environment with neither plugin nor keybinding installed. Verify the first named Team, initial seat and separate notice state in Teams. Follow the actual notice from the coordinator pane using Member authority. Verify recovery directions for installation, launch and unconfirmed notice delivery.
