+++
date = "2026-12-08"
area = "Configuration"
title = "Keep enrolled credentials in the native keyring or owner-only files"
status = "Adopted"
experiment = "Exercise explicit input precedence and keyring fallback with an injected keyring and temporary user data directories. Compare an open file descriptor across replacement. Inspect JSON provenance for a source kind without a secret or storage identifier."
result = "The Linux integration tests exercise Client selection, Worker storage, credential isolation, unsafe files, rejected enrollment, atomic replacement, and redacted provenance. Live keyring and latency measurements are pending."
reason = "Client enrollment prefers the operating system keyring. The default user data directory supports headless Clients and Workers without a setup flag. Credentials stay separate from shared TOML and bind to one origin and scope."
details = "[Shared configuration startup latency](../config/shared-config-startup.md)"
+++
