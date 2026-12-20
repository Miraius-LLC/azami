# Clarify Task read and create recovery

A verified coordinator needs a distinct diagnostic when a full Task ID is
absent from their selected Team. An uncertain Task create also needs an
inspection command when its Team could not be resolved.

- Reuse the existing Task-not-found diagnostic for a full ID checked within
  the coordinator's authorized Team.
- Show how to inspect Tasks and explain the lookup-only form of Task create.
