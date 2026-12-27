## Why

A newly seated agent window can wait indefinitely for its first conversation even when a coordinator has already sent it work.

## What Changes

- Allow a capable terminal adapter to deliver the first Task or Message body to a verified window.
- Preserve a shared first-input reservation across conversation attachment and Worker replacement.
- Keep the window waiting when the terminal adapter cannot affirm that input is appropriate.
