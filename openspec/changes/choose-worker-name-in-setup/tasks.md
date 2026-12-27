## 1. Setup name step

- [ ] Cover fresh and enrolled Workers, set and empty values, unavailable OS names, and interactive and unattended entry paths.
- [ ] Add name selection and the result to full setup. Preserve the current terminal and agent-scoped behavior.

## 2. Save and publish

- [ ] Use the existing Worker configuration selection and checked TOML edit. Verify that other fields and comments survive and that failed saves preserve the original.
- [ ] Verify first enrollment uses the saved name and an existing Worker publishes it through explicit restart with the same Node and seats. Update the setup guide.
