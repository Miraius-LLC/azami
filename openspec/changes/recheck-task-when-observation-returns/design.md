## Decisions

Retain the binding revision of the most recent recovery check. An
accepted observation wakes the existing recovery stream and lets it
revisit deferred candidates. Only the original window and conversation
with newer binding evidence can advance a check after an observation
failure. The same check, successor reservation, and input admission
continue to control whether the Task can be delivered.
