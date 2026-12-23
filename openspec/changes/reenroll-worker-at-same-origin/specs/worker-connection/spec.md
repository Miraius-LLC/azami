## ADDED Requirements

### Requirement: Re-enroll a Worker after a Ledger rebuild at the same origin

The CLI SHALL provide `azami worker forget SERVER` to remove the active
local Worker credential for the canonical origin named by the caller.
The command SHALL require no Server connection and SHALL preserve Client
credentials, pending enrollment state, saved origins, and HTTPS trust.
After a fresh join, managed Receipt intake SHALL use the Node authenticated
by the new delivery child and keep pending evidence scoped to its Node.

#### Scenario: Join a fresh Ledger after forgetting a stale credential

- **WHEN** an installation has a Worker credential issued by the previous Ledger and explicitly forgets it at the same origin
- **THEN** a normal join can proceed through the existing Server approval and register a new Node
- **AND** the CLI shows the `azami worker join SERVER --code` command for that origin
- **AND** credentials for another origin or scope remain available

#### Scenario: Worker startup is rejected after a Ledger rebuild

- **WHEN** the Server rejects the saved Worker credential at startup
- **THEN** the CLI retains `client_authentication_failed`, exit 12, and `retry_safe: false`
- **AND** it asks the user to verify the configured origin and, after confirming a rebuild at that origin, use `azami worker forget SERVER` before `azami worker join SERVER --code`

#### Scenario: The Server rejects the old Worker credential during replacement

- **WHEN** an authenticated inspection for `worker join --code --replace` is refused because the Server rejects the saved Worker credential
- **THEN** the CLI reports the authentication failure before displaying an approval code and gives `azami worker forget SERVER` as its next command
- **AND** the local credential is only removed when the caller explicitly runs that command

#### Scenario: A new Node attaches after the previous child detaches

- **WHEN** a verified delivery child attaches at the same origin with a different Node after the previous child has detached
- **THEN** managed Receipt intake opens for the new Node
- **AND** the previous Node's evidence remains stored under the previous Node and is unavailable to the new child

#### Scenario: A different child attempts to replace an active child

- **WHEN** a different child attempts to attach while the previous child is still attached
- **THEN** Receipt intake rejects the attachment and preserves the previously selected Node
