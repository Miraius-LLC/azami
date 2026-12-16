## 1. Verify and own the Claude launch

- [ ] 1.1 Prototype the opt-in parent in a disposable terminal. Verify direct input, foreground job control, resize, Ctrl-C, manual child exit, same-terminal startup, cwd and saved transcript. Exercise launch-scoped startup proof before the first turn and reject mismatched launch IDs, unrelated processes and stale startup reports.
- [ ] 1.2 Verify live attachment admission in a disposable real Claude TUI in four orders: switch first, admission first, lost COMMIT reply, and runtime or Worker disconnect. If a switch wins, verify zero input in either session and zero old writes. Test hook loss, timeout and a fresh Prepare after UUID return. Separate confirmed rollback before sending COMMIT from unknown after sending. Confirm outcomes or prove fencing before releasing admission. A timeout alone cannot release it. Leave managed authority disabled if the runtime cannot do this while keeping human interaction bounded.
- [ ] 1.3 Wire the managed registration path into the existing enrolled Worker and seated CLI entry. Test startup with Herdr configuration, socket and initial observation absent. Verify copied context, parent loss and stale startup proof cannot authenticate the managed Member.

## 2. Reserve and complete an explicit restart

- [ ] 2.1 Persist one reservation per existing Command ID with a migration policy. Test same-ID replay and distinct IDs racing for the same old placement, parent and exited launch. Require one live reservation, hold and spawn and no orphan from the losing request. Under the writer fence test Task and Delivery admission, pre-claim invalidation and delayed claim after Server replacement.
- [ ] 2.2 Apply the existing empty-handover Role transfer after startup and reauthorization. Test all post-claim invalidations, definitive no-start versus uncertain start, unseated disposition, late Receipts, deliberate retirement of old placement and command replay. Run focused SQLite and PostgreSQL tests and verify any generated protocol changes.
- [ ] 2.3 Add localized help and failures for restart and read-only inspection. Test an unconfirmed reservation still reports its sent ID, a replacement coordinator can inspect a same-Team reservation with no effects, and a former or other-Team coordinator is refused. Verify `--fresh` cannot be combined with lookup and run the command-surface check.

## 3. Verify the terminal boundary

- [ ] 3.1 Add a Herdr manifest entry for the parent in an ordinary pane. Verify terminal layout and lifecycle handling affect only the disposable pane, and Herdr reports supply no managed seat authority.
- [ ] 3.2 In an isolated environment with the Herdr provider, settings, socket and initial observations absent, start the Worker, seat via launch proof, execute an existing Member command, deliver one Task and record one Receipt. Repeat exit, explicit fresh restart, new Member placement and delivery through the optional Herdr adapter. Claim support only for hosts tested end to end.
