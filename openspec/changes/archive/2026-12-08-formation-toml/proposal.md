## Why

A Formation Run starts from a validated definition. A versioned TOML format
lets people share definitions and correct mistakes before starting a Run.

## What Changes

- Parse Formation definitions from TOML text in the Formation domain crate.
- Define version 1 with a Formation ID, Roles, a coordinator, and optional
  Assignment defaults.
- Report invalid definitions with an English message, line, and column.

## Capabilities

### New Capabilities

- `formation-definition`: Versioned TOML definitions and source diagnostics.

## Impact

The Formation domain gains a parser and tests. Starting a Run and seating
Members remain separate operations.
