+++
date = "2026-12-08"
area = "Localization"
title = "Keep locale-independent message values in azami-i18n"
status = "Adopted"
experiment = "Compare a dedicated key-and-value package with keeping those types in the reusable localization API."
result = "The design gives keys and named values one public home and preserves the separate handoff interface. Performance: not measured."
reason = "The types are the renderer's input contract and require no domain or adapter dependencies."
+++

`azami-i18n` owns generic message keys, named values, locale selection,
and formatting. The Worker and human-facing clients can use the same
types. The Message delivery proposal assigns handoff and evidence to
`azami-message`. The API server carries
language-independent facts through the protocol.

The localization design defines an implementation comparison for CLI help
and Worker guidance. Record the baseline, sample counts, output parity,
and timing results when that comparison is run.

The library tests cover explicit preferences, native
Linux locale ordering, Fluent resource errors, and English and Japanese
rendering with fixtures. The workspace check rejects outgoing workspace
dependencies from `azami-i18n` and paths from the API server to it.
Latency budgets and paired measurement fixtures are tracked in the
localization design.

The CLI resolves the display preference through shared configuration before
parsing and keeps the selected language with the invocation. Operational
server settings still use their existing loading and error path. The CLI
smoke test covers help and version output and the server failure contract
with a malformed user file. The language selection test supplies a fixed
OS preference and checks missing, malformed, and valid user files.
The paired help comparison will use the same user file for the baseline
and candidate.

A standalone Cargo consumer verified release-source distribution by
resolving a local fixture tag at `64a8193` in an isolated Git repository.
The test passed with exact English and Japanese output from its own
Fluent resources.
The dependency graph contains no Formation, Herdr, or other Azami
workspace crate. The fixture verifies distribution and rendering.
External process activation and the versioned JSON exchange are
covered by the plugin contract.

Configuration explanations can use the same resolver as rendering to get
the effective language and its source. An explicit or OS preference for
English retains that source. An unsupported explicit value, unavailable
configuration, or exhausted OS preferences reports English fallback.
Tests cover each outcome. This change adds no extra preference lookup.

The CLI and Worker embed the root English and Japanese Fluent resources.
Their build scripts check required message values and argument names
against the catalog entries, including variables in selector arms.
An isolated build fixture rendered both languages and failed when one
translation used a different argument name. The container build context
copies the same resources. The paired latency measurements remain open in the localization tasks.

The CLI applies Fluent descriptions, headings, and examples to the
clap-derived tree before parsing. Executable tests exercise help in both
languages, configuration precedence, and rejection of invalid flag
placement. A unit test covers the argument terminator. The paired CLI help and Worker guidance timings remain in the
[workflow measurement plan](../../../openspec/changes/archive/2026-12-28-measure-formation-workflow/tasks.md#1-compare-cli-and-worker-rendering).
