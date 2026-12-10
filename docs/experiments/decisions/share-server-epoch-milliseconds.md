+++
date = "2026-12-11"
area = "Server"
title = "Share the server epoch-millisecond conversion"
status = "Adopted"
experiment = "Share the SystemTime conversion used by Run commands and Worker registration. Preserve each RPC's clock error code and message."
result = "The focused unit tests cover submillisecond truncation, times before the epoch, integer overflow, and both RPC error mappings. Performance: not measured."
reason = "A single conversion gives both callers the same numeric rules. Each caller keeps its existing RPC error."
+++
