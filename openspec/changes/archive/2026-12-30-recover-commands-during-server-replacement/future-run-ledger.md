## Future requirements

Stage 2 is tracked under [next-release verification](../../../../docs/roadmap/v0-0-3.md#next-release-verification).

### Requirement: Activate a gated Event version at its first committed append

The adapters SHALL advertise reader support independently of activation.
For sequential replacement after confirmed prior drain, retirement and
exit, they SHALL activate a new gated pair only in the transaction that
first commits an Event with that pair. The writer fence SHALL order reader
admission and append. An unresolved incompatible registration SHALL block
the first write even when its lease expires. Existing activated pairs SHALL
remain durable and constrain reader admission.

#### Scenario: Open a Ledger without using a new encoding

- **WHEN** a candidate advertises an additional codec and starts, renews, or retires without appending an Event with that pair
- **THEN** the pair remains inactive
- **AND** an otherwise compatible prior reader can reopen the Ledger and read shared-format writes

#### Scenario: Keep an expired but unresolved reader fenced

- **WHEN** an old reader can still hold a request admitted before lease expiry, or its retirement did not complete
- **THEN** the adapters block an incompatible first append before execution and permit eligible shared-format operations
- **AND** they do not wait under the writer fence or use expiry as proof of safe removal

#### Scenario: Probe the first reoffer without activating its format

- **WHEN** Worker Check/Seal or reoffer readiness inspects an unused gated pair
- **THEN** it evaluates whether the pair can be appended with the current reader set and leaves activation unchanged
- **AND** the fenced append rechecks support and commits activation with the first Event and its command result

#### Scenario: Race reader admission and a first append

- **WHEN** admission of an incompatible reader races a first append
- **THEN** the writer fence orders them so that admission blocks the new format or the committed activation blocks reader admission
- **AND** a refused or rolled-back append leaves no newly active pair, Event, or command result
