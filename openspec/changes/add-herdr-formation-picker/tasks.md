# Tasks

## 1. Connect the picker to Formation Runs

- [ ] 1.1 Wire one Herdr manifest action to a centered popup. Read the invoking context, restore focus, handle another active modal, and document a user-chosen unused key.
- [ ] 1.2 Connect the live popup to the shared client and resolved configuration. Show ready, identity pending, stale and unavailable observations.
  - [x] 1.2.1 Open the picker through the shared client and exercise the projection at the picker boundary with fixture responses. Keep Role order, pane and session identity, and revision checks in the view.
  - [ ] 1.2.2 Verify refresh and stale placement rejection in the native popup. Carry binding revisions for selected panes and require renewed confirmation after a relevant change.
- [ ] 1.3 Accept one explicit Formation TOML and the required Team name. Under the existing Operator authority, submit one create request with all confirmed initial seats after review. Verify no partial effect, verified authority, policy restrictions, and recovery by original Team ID and Command ID after an uncertain response.
- [ ] 1.4 Require one owner-only record with original server, authority, IDs and complete secret-free replay input to be durable before dispatch. Test zero create requests when the record write fails, intent cannot be safely saved, or the slot is occupied. Keep mismatched-authority and inconclusive-read checks. Close and reopen just after saving before dispatch, after dispatch before commit, and after commit with the reply lost. Verify manual retry with the original IDs and exact input yields one Team in each case with valid input and authority, even when the original TOML is edited. Verify no automatic send.
- [ ] 1.5 Test committed-result lookup before live validation. Withhold the reply after commit, change the observation and reuse the former name on another Team, then verify the original Command ID returns its result. Test that a definitive name conflict preserves the form and seating and a definitive stale rejection preserves unaffected choices. Edits require renewed confirmation.

## 2. Implement keyboard selection and confirmation

- [ ] 2.1 Preserve the Picker draft when switching tabs and implement the live role selection, review, confirmation and cancellation flow.
  - [x] 2.1.1 Exercise the draft and its English and Japanese display through a fixture client. Verify cyclic Role selection, focus changes, confirmation, discard, and that internal identifiers stay out of the display.
  - [ ] 2.1.2 Connect keyboard input and redraw to the server-backed draft. Check Role order, duplicate targets, confirmation focus and unchanged state on Escape before submission.
- [ ] 2.2 Check switching among Picker, Teams and Settings with a draft in progress. Verify that only explicit creation confirmation submits a write.

## 3. Render and localize the picker

- [ ] 3.1 Use the typed Team directory and status reads. Verify authoritative names, pagination, detail fetched only for the selected ID, authorization, and the distinct empty and unavailable states.
- [ ] 3.2 Render English and Japanese controls and actionable failures through the shared catalog. Verify display preference precedence, fallback and narrow layouts.
- [ ] 3.3 Reuse public configuration resolution for endpoint, language, mode and correction locations. Verify credentials never render and Settings changes no files or Herdr configuration. Document the unused-key guidance and put Auto Title in a separate coexistence note.

## 4. Verify native integration

- [ ] 4.1 Keep the existing fixtures and add coverage for creation confirmation, cancellation, stale bindings, authorization boundaries, unknown outcomes and read-only tabs. Verify recovery commands against the current parser.
- [ ] 4.2 Run an isolated native Herdr smoke check for action launch, tab navigation, busy popup, focus restoration, key choice and unchanged pane labels. Verify the matched v0.0.3 release and Team naming prerequisite.
- [ ] 4.3 If measuring latency, preregister action-to-frame, key-to-frame or observation refresh timing as appropriate and record conditions, results and any adoption decision according to the experiment contract.
- [ ] 4.4 Publish one first-install guide outside the popup with the verified Herdr version, pinned manifest source and install command, qualified keyless launch, existing Operator and Worker setup, and sample TOML. Follow it end to end in an isolated environment with neither plugin nor keybinding installed. Verify the first named Team and initial seat in Teams and the recovery directions for installation and launch failures.
