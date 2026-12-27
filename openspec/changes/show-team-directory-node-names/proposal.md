## Why

Team directory consumers need the registered display name of each coordinator's Node to identify Teams on different machines. The response already defines the field.

## What Changes

- Populate the existing coordinator Node name for authorized Team directory rows.
- Include the name in CLI JSON and preserve terminal output.

## Impact

The Server enriches a page with one batch lookup. The wire schema, authorization, pagination, and terminal columns stay the same.
