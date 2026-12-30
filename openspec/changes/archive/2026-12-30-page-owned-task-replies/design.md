## Decisions

Use per-entry cursors already supplied by the Server. The local relay budgets the serialized Task objects, separators, and reply envelope together. When size limits the page, it returns the cursor from the last included entry. For a complete page, it uses the Server continuation. If the relay cannot safely provide a page and a continuation, it sends the existing unavailable result.
