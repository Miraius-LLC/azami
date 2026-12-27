## First input

The Server reserves one pending Task or Message for the current window and commits its receipt reference before offering input. A positive handoff or an ambiguous result retains that reservation. Only an explicit before-input refusal releases it. The normal route skips deliveries with a retained first-input reservation, including after the session becomes known.

The adapter asks the terminal host for affirmative idle evidence immediately before requesting input. This prevents Azami from answering folder trust, hook review, sign-in, or update prompts on the user's behalf. The host exposes readiness and prompt submission as separate operations. A confirmation can still appear in the interval between the readiness reply and the host applying the input.

Receipt evidence comes from the existing reference in the receiving conversation's user input, including when a draft precedes the delivered body.
