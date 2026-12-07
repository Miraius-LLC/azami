+++
date = "2026-12-08"
area = "Configuration"
title = "Reuse the TOML parser and validate server origins with URL"
status = "Adopted"
experiment = "Use the existing locked serde and toml versions for typed file schemas and located diagnostics. Use the existing locked url crate to parse and validate a credential-free HTTP or HTTPS origin. Keep tempfile test-only."
result = "File discovery, schema and redaction are covered by config tests. CLI startup and resolver performance are not measured."
reason = "The same TOML parser is already used for Formation and server files. URL parsing keeps credential and origin validation out of handwritten string parsing. Neither dependency adds a workspace edge from config to another azami crate."
details = "[Shared configuration startup latency](../config/shared-config-startup.md)"
+++
