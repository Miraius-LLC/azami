The Server's typed rejection proves the command did not commit. Pass the
rejection through both standalone and prepared calls as a manual retry. Keep
transport replay and unknown-outcome handling separate from this refusal.

Calculate the terminal estimate from the existing absolute deadline and
the CLI clock, rounding up to whole seconds. The Server checks expiry when
the caller repeats the command. Preserve the structured timestamp and
inspection command for automation, and render general retry guidance when
a deadline is unavailable.
