## Decisions

Retain the revision from the last scheduled check. Observations wake
the existing recovery stream without changing its page order. When
the stream reaches a Task waiting for observation, it reads the original
window, conversation, and revision together. An early check consumes
that opportunity while preserving the scheduled deadline. The same
check, successor reservation, and input admission continue to control
whether the Task can be delivered.
