# Tasks

## 1. Create Teams through enrolled Workers

- [x] 1.1 Wire one Herdr manifest action to a centered popup. Read the invoking context, restore focus, handle another active modal, and document a user-chosen unused key.
- [x] 1.2 Connect the live popup to the shared client and resolved configuration. Show ready, identity pending, stale and unavailable observations.
  - [x] 1.2.1 Open the picker through the shared client and exercise the projection at the picker boundary with fixture responses. Keep Role order, pane and session identity, and revision checks in the view.
  - [ ] 1.2.2 Verify refresh and stale placement rejection in the native popup. Carry binding revisions for selected panes and require renewed confirmation after a relevant change.
- [ ] 1.3 On the named Team base, accept one explicit Formation TOML and required name. Ship the Server and unseated CLI path first. Derive owner from the durable enrollment and preserve explicit Operator and Member follow-on semantics. Verify existing enrollments on the same Ledger, unjoined and revoked credentials, wrong origin and no Operator token or new approval. With a valid Worker credential, assert denial and no side effects for existing Team writes, ordinary reads, registration revocation and Ledger administration. Verify that without client endpoint configuration the enrolled path uses the saved origin and the Operator path returns an explicit command without making a request.
- [ ] 1.3.1 Add the create-scoped same-owner pane projection and atomic vacancy check across all active Teams. Cover remote vacant panes, a remote Picker coordinator, CLI with a local coordinator and remote helpers, competing creates and seating mutations, stale bindings, session replacement, a foreign owner and an occupied pane. Verify zero changes to other Teams on any refusal.
- [ ] 1.3.2 Record Worker-created Node and pane attribution separately from the owning Operator and coordinator. Show it in existing authorized `team list` text and JSON. Verify programmatic invocation uses the same scope and does not imply human presence or confer audit reads beyond existing visibility.
- [ ] 1.3.3 Gate final binding checks through commit. Inject remote generation and session changes after vacancy checks and before the final guard. Race registration revocation through the Ledger writer in both orders. Assert an invalidated draft leaves no Team, seats or notice. Assert the encoded projection omits occupied and foreign panes.
- [ ] 1.3.4 Show the optional purpose only in authorized Team detail. Test preservation through replay, changed-intent rejection, absent purpose, and invalid length or line breaks.
- [ ] 1.4 Require one owner-only record with original server, authority, IDs and complete secret-free replay input to be durable before dispatch. Test zero create requests when the record write fails, intent cannot be safely saved, or the slot is occupied. Keep mismatched-authority and inconclusive-read checks. Close and reopen just after saving before dispatch, after dispatch before commit, and after commit with the reply lost. Verify manual retry with the original IDs and exact input yields one Team in each case with valid input and authority, even when the original TOML is edited. Reopening the popup must not dispatch creation automatically.
  - [ ] Show the normalized purpose in confirmation, retain it across a name conflict, reject secrets before saving, and verify reopening submits the exact saved purpose.
  - [x] 1.4.1 Save a single private record without overwriting a previous attempt and restore the exact draft after reopening against fixtures. Keep the live send path closed until named creation is wired.
- [ ] 1.5 Test committed-result lookup before live validation, including CLI retry after the original pane becomes seated by the successful create. Withhold the reply after commit, change the observation and reuse the former name on another Team, then verify the original Command ID returns its result. Reject changed input and uncertain lookup without creating a new Team. Test that a definitive name conflict preserves the form and seating and a definitive stale rejection preserves unaffected choices. Edits require renewed confirmation.
- [ ] 1.6 Provide exact, read-only Operator recovery for a permanently revoked source. Cover both committed and absent results, lost replies, a racing old request, a replacement Node and an inconclusive result.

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

After named create and the Team Message notification path with temporary
native route recovery are integrated:

- [ ] 3A.1 Add the initial coordinator notice to the shared Server create transaction, including stable Delivery ID and placement epoch. Reuse the bounded notice scanner, reservations, admission and Receipt path. Cover rollback, capacity skip, no initial seat, create replay, Server crash after commit before reservation, competing scans, expired Worker generations and restored backups.
- [ ] 3A.2 Render only the Team ID, fixed coordinator role statement and reading commands in English and Japanese. Return current notice evidence through CLI create and authorized Team detail. Test large rosters, lengthy or multiline Roles, multiple Team seats, remote coordinator first use, the emitted commands with the integrated CLI, and unavailable authorization without credential discovery or a write.
- [ ] 3A.3 Exercise Codex and Claude fixtures with both create entry points. Cover a busy turn, transient disconnect, definitive non-submission, missing Receipt, lost reply after provider input, coordinator move or replacement, and no fallback typing. Count the committed Team, registered notice, and provider inputs separately. Gate release on the integrated native smoke check.
- [ ] 3A.4 Test temporary native route failure followed by restoration in the same Worker generation, with one effective input. Keep possible input fenced after recovery.

## 4. Verify native integration

- [ ] 4.1 Keep the existing fixtures and add coverage for creation confirmation, cancellation, stale bindings, authorization boundaries, unknown outcomes and read-only tabs. Verify recovery commands against the current parser.
- [ ] 4.2 Run an isolated native Herdr smoke check for action launch, tab navigation, busy popup, focus restoration, key choice and unchanged pane labels. Verify the matched v0.0.3 release and Team naming prerequisite.
  - [x] 4.2.1 Verify keyless launch, the three tabs, busy popup, focus restoration and reopening with a saved record in a disposable named Herdr session against a read fixture.
- [ ] 4.3 If measuring latency, preregister action-to-frame, key-to-frame or observation refresh timing as appropriate and record conditions, results and any adoption decision according to the experiment contract.
- [ ] 4.4 Publish one first-install guide outside the popup with the verified Herdr version, pinned manifest source and install command, keyless launch, existing enrollment or initial Worker setup, and sample TOML. Follow it end to end without an Operator token on the enrolled Picker/CLI machine. Verify the first named Team, seat and notice, then follow the notice using Member authority. Document the current authority rules, the fresh Ledger's one-pass pairing and origin verification, and recovery directions for installation, launch and unconfirmed notice delivery.
