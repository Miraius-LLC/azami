## Decision

Use the initial window inventory to bind unmarked seats and narrow the waiting-row query by pane and stable window ID. Read the current inventory after the waiting rows and use it for the dispatch decision. Attachment publishes the observation before it commits the seat, so a read that sees the attachment can use the newer inventory.

Keep the existing writer and subscription rules. No new database query, wait, or retry is needed.
