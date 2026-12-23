## Context

Windows already runs the enrolled Worker in the foreground using its saved
origin, Credential Manager entry and trust configuration. Worker service
commands currently dispatch to the macOS and Linux adapters. The native Windows
verification guide already uses a limited Task Scheduler principal with
interactive logon to exercise Credential Manager.

## Goals / Non-Goals

- Use the existing Worker service commands for per-user login startup on Windows.
- Reuse enrollment and the Worker lifecycle. Distinguish the registered task,
  the current Worker process and its connection to the Server.
- Preserve the existing foreground startup and macOS and Linux service paths.
- Windows service accounts, machine startup, and changes to Server, Worker
  transport and Ledger contracts are outside the scope.

## Decisions

### Register a task for the current Windows user

Use a deterministic task name derived from the current user's SID and an
AtLogon trigger for that SID. Use a limited principal with
[InteractiveToken logon](https://learn.microsoft.com/en-us/windows/win32/taskschd/principal-logontype)
and
[IgnoreNew](https://learn.microsoft.com/en-us/windows/win32/taskschd/taskschedulerschema-multipleinstancespolicy-settingstype-element).
Configure the task to run for the life of the Worker. The Worker handles
connection recovery as it does in the foreground. Installation from the user's
interactive session registers and requests a start. Repeating installation
with the same settings reuses the registration and the running instance.

Keep Scheduler calls in the Windows service adapter. Use the inbox Windows
PowerShell ScheduledTasks interface with fixed operations. Pass resolved
executable, configuration and working directory as data. Launch the selected
Azami executable with an absolute path and configuration path. Resolve the
working directory at install time. Keep credentials in the existing
Credential Manager path and private CA material in the existing trust path.
Store the enrolled Server origin at installation so later changes to the
interactive CLI's selection do not redirect the installed Worker.

Keep service metadata and logs in protected per-user storage. Before starting,
changing or deleting a task, check the recorded ownership and the registered
principal, trigger and action. Refuse a conflicting or unverified registration.
Use the same per-user operation lock for these checks and the lifecycle action.
If registration succeeds and start fails, preserve the registration and report
what remains installed.

### Reuse Worker startup and stop it cooperatively

Use a Windows managed entry that supplies a cooperative stop signal to the
existing enrolled Worker loop. Reuse the local named-pipe peer and logon
checks for control and verify the managed process against its instance identity
before signalling it. Record the running build and connection state from that
same live instance. Scheduler registration and task state can be read when the
Worker is unavailable. Scheduler state alone cannot establish connection
readiness.

Restart and uninstall request cooperative stop and confirm process exit within
one absolute deadline. Restart then starts the registered task once.
Uninstall removes the verified registration after exit and preserves enrollment,
trust, configuration and logs. If exit or ownership cannot be verified, return
the operation's failure with the observed state. No replacement instance is
started while the earlier instance may still be active.

## Risks / Trade-offs

- The Scheduler starts one Worker for the user's profile. A second sign-in
  for the same user does not launch another Worker while that task is running.
  Control requires a verified instance in the current user's logon.
- Sign-out is controlled by Windows. Verify login startup after a fresh
  interactive sign-in separately from the cooperative restart and uninstall
  paths. An SSH session or a desktop reconnect cannot demonstrate login startup.
- The Windows getting-started guide will cover enrollment, private CA trust
  when needed, the four lifecycle commands, and how to tell whether the
  Worker is connected.
