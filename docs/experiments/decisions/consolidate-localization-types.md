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

The first library implementation exercises explicit preferences, native
Linux locale ordering, Fluent resource errors, and English and Japanese
rendering with fixtures. The workspace check rejects outgoing workspace
dependencies from `azami-i18n` and paths from the API server to it.
CLI help and Worker handoff latency remain unmeasured while those
entry points are still awaiting localization integration.
