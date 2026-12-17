## Design

Use the same user-domain Keychain and service and account identifiers. Keep the native lookup, update, and add as separate operations so the caller can distinguish an explicit denial of creation from an uncertain write. Only a confirmed missing item followed by errSecInteractionNotAllowed on add qualifies for the existing protected-file write. The read and forget commands keep using the existing stores.
