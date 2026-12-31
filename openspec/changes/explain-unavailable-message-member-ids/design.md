## Decision

Resolve all selectors through the existing Server path. Explicit seat
configuration can contain a valid custom Member ID with any digit count,
so the CLI cannot decide from the spelling alone that an ID is invalid.

Append the hint only to a destination-unavailable diagnostic for an
explicit `id=member-…` whose non-empty suffix consists of ASCII hex
digits and has neither the generated ID length nor the short reference
length. The hint reports the count without repeating the recipient ID.
