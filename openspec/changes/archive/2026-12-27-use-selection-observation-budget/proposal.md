## Why

A seated caller can be refused when a live read of its window runs longer
than the per-window budget used for a background inventory.

## What Changes

- Let a live check of one selected window use the remaining lookup budget.
- Require fresh evidence of the same window and conversation before using the
  existing seat.
