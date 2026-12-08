## ADDED Requirements

### Requirement: Resolve the trust established during enrollment

After successful private pairing, the enrollment store SHALL save the
full certificate fingerprint for the exact HTTPS origin with the
scoped credential. The resolver SHALL pass the stored pin to the shared
client only for the matching origin. Configuration diagnostics SHALL
identify the trust source without exposing enrollment secrets.

#### Scenario: Load trust for an enrolled private endpoint

- **WHEN** the resolved server origin matches a private enrollment
- **THEN** the shared client receives the stored pin for that origin
- **AND** `azami config explain` identifies the enrollment as the trust source without exposing credentials
