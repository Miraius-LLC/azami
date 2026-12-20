# terminal-brand Specification

## Purpose

Provide a consistent, width-aware Azami wordmark for interactive setup and the Herdr popup.

## Requirements

### Requirement: Present a shared terminal mark

The terminal renderer SHALL provide horizontal and stacked artwork for
setup and compact popup headers. It SHALL show the name Azami as literal
text, account for each Braille cell as one terminal column, and display
the same characters regardless of color support.

#### Scenario: A terminal supports fewer colors

- **WHEN** a caller renders on a terminal with limited color support
- **THEN** the renderer uses that color depth for the flower
- **AND** a non-terminal output or NO_COLOR receives the same characters without color escapes

### Requirement: Fit the horizontal mark in the Herdr popup

The Herdr popup SHALL show the horizontal compact mark when it fits
without preventing the existing controls and review from being displayed.

#### Scenario: There is too little room for the compact mark

- **WHEN** the popup is too narrow or short for the compact mark
- **THEN** the popup uses a one-line title when it fits
- **AND** an otherwise complete review remains available

### Requirement: Fit the horizontal mark in interactive setup

The first interactive setup screen SHALL show the horizontal mark above
the language choice. Setup SHALL use the one-line wordmark when space
is limited and preserve room for input and controls.

#### Scenario: Setup runs without the interactive screen

- **WHEN** setup runs with explicit non-interactive consent, requests JSON, or cannot open a terminal screen
- **THEN** setup prints no brand artwork
