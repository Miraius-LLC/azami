## Decisions

- Render the existing Member overview before the existing Receipt loop in
  the terminal formatter shared by direct and prepared Team status. Continue
  to serialize the same status data in JSON.
- State both systemd recovery cases in the existing localized diagnostic.
  Path validation can fail before a service is inspected, so the diagnostic
  explains which advice applies without probing the untrusted path.
