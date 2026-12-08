+++
date = "2026-12-08"
area = "Configuration"
title = "Render configuration explanations at the CLI boundary"
status = "Adopted"
experiment = "Resolve the local settings before rendering. Use one public explanation model for both formats, with the failure report sent through the same output mode as the requested explanation."
result = "The CLI smoke cases cover the environment override, nested repository discovery, failure diagnostics, secret omission, and the stdout and stderr contract. Startup latency is not measured here."
reason = "The config crate owns effective values and source names. The CLI owns rendering and its failure contract, so a failed resolution cannot emit a partial explanation."
details = "[Shared configuration startup latency](../config/shared-config-startup.md)"
+++
