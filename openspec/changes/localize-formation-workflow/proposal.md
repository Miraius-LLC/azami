# Localize the Formation workflow

## Why

The CLI already resolves its presentation language and maps server codes
to known diagnostics. The Worker embeds the guidance catalog. Further
workflow surfaces need coverage of repository language policies,
approved server interpolation values, and recorded guidance.

## What changes

- Exercise shared language settings and English/Japanese parity across
  CLI, picker, and Delivery views.
- Add locale-independent named error values to the protocol when ready.
  Render them on clients and keep the server and machine output
  language-independent.
- Record and render guidance with the Run's language, preserving the
  original body, replay compatibility, and pre-input safety.
- Build on the existing localization, Message delivery, and Run
  lifecycle specs. Web rendering and controlled latency measurements
  have their own follow-ups.
