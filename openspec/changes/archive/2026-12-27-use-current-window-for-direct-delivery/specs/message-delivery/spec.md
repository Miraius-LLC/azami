## ADDED Requirements

### Requirement: Use the current window for missing-window notices

The Server SHALL determine window availability from observations taken after reading the waiting Delivery rows. A missing window SHALL still produce its sender notice on the same dispatch.

#### Scenario: A waiting conversation attaches during dispatch

- **WHEN** the recipient's conversation attaches after the Server takes the window inventory used to prepare the query and before it reads the waiting rows
- **THEN** the Server offers the original Message to the attached conversation
- **AND** it does not record a missing-window notice for that Message

#### Scenario: The seated window remains absent

- **WHEN** the window is still absent when the Server reads the current observations for a waiting Message
- **THEN** the Server offers the sender notice in the same dispatch
