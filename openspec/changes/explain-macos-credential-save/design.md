## Design

Use the same user-domain Keychain and service and account identifiers. Keep the native lookup, update, and add as separate operations so the caller can distinguish an explicit denial of creation from an uncertain write. Only a confirmed missing item followed by errSecInteractionNotAllowed on add qualifies for the existing protected-file write. The read and forget commands keep using the existing stores.

Look up the existing item by reference in that same Keychain. Retrieving the
old password would require read authorization before the update has a chance
to run. The save uses the item's normal write authorization. It does not
unlock a Keychain or change its access controls. Keep the failure stage and
OSStatus and classify the reason once for the terminal and JSON reports.
An interaction refusal can indicate a locked Keychain or a session that
cannot present a request, so the diagnostic guides both checks.

When a protected-file credential exists, remove it only if normal interactive
selection returns the exact new credential from the Keychain. If selection
fails or still chooses an older value, keep the protected file and report
cleanup as unconfirmed. A save with no protected file needs no read-back.
