## Approach

Use the Windows Worker's existing owned-caller rendezvous to recover and
recheck the pane, session, and launch generation. Feed that binding to the
same Formation dispatcher used on Unix. Keep the server-side authorization
and placement checks. Retain the existing Operator entry points.
