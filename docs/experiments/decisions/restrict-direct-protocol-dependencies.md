+++
date = "2026-12-10"
area = "Workspace checks"
title = "Restrict direct protocol dependencies from client surfaces"
status = "Declined"
experiment = "Consider removing the unused direct protocol allowances for the CLI, MCP, Web, and Worker crates while preserving access through the shared client."
result = "Static inspection found no direct protocol dependency from these four crates at b3f31b2. No implementation or performance measurement."
reason = "Keep new workspace checks focused on protecting users. Tightening an unused allowance provides no demonstrated protection for the current dependency graph."
+++
