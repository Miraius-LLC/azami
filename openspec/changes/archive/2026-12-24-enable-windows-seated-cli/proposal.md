## Why

Windows can verify an owned conversation through the local Worker, but the
seated CLI dispatch is Unix-only. Commands can report a credential failure
without attempting to verify the caller.

## What Changes

Use the existing verified command entry on Windows. Keep platform-specific
operations gated by the capability they require.
