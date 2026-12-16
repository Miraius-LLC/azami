## 1. Verify and own the Claude launch

- [ ] 1.1 Prototype the opt-in parent in a disposable terminal. Verify direct input, foreground job control, resize, Ctrl-C, manual child exit, same-terminal startup, cwd and saved transcript. Exercise launch-scoped startup proof before the first turn and reject mismatched launch IDs, unrelated processes and stale startup reports.
- [ ] 1.2 Verify provider-owned current-attachment admission with a real supported Claude TUI. Pause before native enqueue and between Prepare and Execute, then make clear or resume win. Assert zero stale input and zero committed Member writes. Exercise hook loss, timeout, UUID return and authority loss at commit. Verify normal human interaction and refuse to enable managed authority on builds without the required ordering.
- [ ] 1.3 Wire the managed registration path into the existing enrolled Worker and seated CLI entry. Test startup with Herdr configuration, socket and initial observation absent. Verify copied context, parent loss and stale startup proof cannot authenticate the managed Member.

## 2. Reserve and complete an explicit restart

- [ ] 2.1 Persist one reservation per existing Command ID with a migration policy. Under the same writer fence, test reservation against new Task and Delivery admission, all pre-claim invalidations, delayed claims after Server replacement, and a repeated request with the same Command ID. Verify one start claim against the exact parent and exited launch.
- [ ] 2.2 Apply the existing empty-handover Role transfer after startup and reauthorization. Test all post-claim invalidations, definitive no-start versus uncertain start, unseated disposition, late Receipts, deliberate retirement of old placement and command replay. Run focused SQLite and PostgreSQL tests and verify any generated protocol changes.
- [ ] 2.3 Add localized help and failures for the restart action and its read-only Command ID inspection. Verify no `--fresh` plus lookup combination dispatches, the ID is available before a lost reply, and the current coordinator can inspect and use normal seating controls to resolve a stuck placement. Run the command-surface check.

## 3. Verify the terminal boundary

- [ ] 3.1 Add a Herdr manifest entry for the parent in an ordinary pane. Verify terminal layout and lifecycle handling affect only the disposable pane, and Herdr reports supply no managed seat authority.
- [ ] 3.2 In an isolated environment with the Herdr provider, settings, socket and initial observations absent, start the Worker, seat via launch proof, execute an existing Member command, deliver one Task and record one Receipt. Repeat exit, explicit fresh restart, new Member placement and delivery through the optional Herdr adapter. Claim support only for hosts tested end to end.
