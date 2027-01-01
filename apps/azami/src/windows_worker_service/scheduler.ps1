$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.Encoding]::UTF8
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
$scheduler = New-Object -ComObject 'Schedule.Service'
$scheduler.Connect()
$folder = $scheduler.GetFolder('\')
$name = 'Azami Worker ' + $request.sid
$entry = 'worker-login'
# Task Scheduler defaults to 7, which puts the Worker and the processes it starts
# below normal. 4 is the one level whose CPU, I/O and memory priorities are all
# normal, as for a program the user starts.
$priority = 4
$priorityRefused = $false

function Find-Task {
    try {
        $folder.GetTask($name)
    } catch {
        if ($_.Exception.HResult -ne -2147024894) { throw }
    }
}

function Account-Sid($identity) {
    if ($identity -match '^S-[0-9-]+$') { return $identity }
    ([Security.Principal.NTAccount]::new($identity)).Translate(
        [Security.Principal.SecurityIdentifier]).Value
}

function Matches-Registration($task) {
    if ($null -eq $request.registration) { return $false }
    $definition = $task.Definition
    $principal = $definition.Principal
    $settings = $definition.Settings
    if ($definition.Actions.Count -ne 1 -or $definition.Triggers.Count -ne 1 -or
        $principal.LogonType -ne 3 -or $principal.RunLevel -ne 0 -or
        (Account-Sid $principal.UserId) -ne $request.sid -or
        $settings.MultipleInstances -ne 2 -or $settings.ExecutionTimeLimit -ne 'PT0S' -or
        $settings.RestartCount -ne 0 -or !$settings.AllowDemandStart -or
        $settings.DisallowStartIfOnBatteries -or $settings.StopIfGoingOnBatteries -or
        !$task.Enabled) { return $false }
    $trigger = $definition.Triggers.Item(1)
    $action = $definition.Actions.Item(1)
    return ($trigger.Type -eq 9 -and $trigger.Enabled -and
        $trigger.UserId -and (Account-Sid $trigger.UserId) -eq $request.sid -and
        !$trigger.Delay -and !$trigger.StartBoundary -and !$trigger.EndBoundary -and
        !$trigger.Repetition.Interval -and !$trigger.Repetition.Duration -and
        $action.Type -eq 0 -and $action.Path -ceq $request.registration.executable -and
        $action.Arguments -ceq $entry -and
        $action.WorkingDirectory -ceq $request.registration.working_directory)
}

function Describe($task) {
    if ($null -eq $task) { return @{ registered = $false; active = $false } }
    if (!(Matches-Registration $task)) { return @{ failure = 'definition_conflict' } }
    $state = [int]$task.State
    $taskState = switch ($state) {
        1 { 'disabled' }
        2 { 'queued' }
        3 { 'ready' }
        4 { 'running' }
        default { 'unknown' }
    }
    return @{
        registered = $true
        task_state = $taskState
        active = ($state -in 2, 4 -or $task.GetInstances(0).Count -ne 0)
        last_result = $task.LastTaskResult
    }
}

$task = Find-Task
$result = Describe $task
if (!$result.failure) {
    switch ($request.operation) {
        'inspect' {}
        'register' {
            if ($null -ne $task) {
                $result = @{ failure = 'definition_conflict' }
                break
            }
            $definition = $scheduler.NewTask(0)
            $definition.Principal.UserId = $request.sid
            $definition.Principal.LogonType = 3
            $definition.Principal.RunLevel = 0
            $definition.Settings.MultipleInstances = 2
            $definition.Settings.ExecutionTimeLimit = 'PT0S'
            $definition.Settings.DisallowStartIfOnBatteries = $false
            $definition.Settings.StopIfGoingOnBatteries = $false
            $definition.Settings.Priority = $priority
            $trigger = $definition.Triggers.Create(9)
            $trigger.UserId = $request.sid
            $action = $definition.Actions.Create(0)
            $action.Path = $request.registration.executable
            $action.Arguments = $entry
            $action.WorkingDirectory = $request.registration.working_directory
            # TASK_CREATE. A different task that appeared after Find-Task is preserved.
            $task = $folder.RegisterTaskDefinition($name, $definition, 2, $request.sid, $null, 3, $null)
            $result = Describe $task
        }
        'start' {
            if (!$result.registered -or $result.active) {
                $result = @{ failure = 'start_failed' }
                break
            }
            if ($task.Definition.Settings.Priority -ne $priority) {
                # TASK_UPDATE. Earlier builds registered the task at the default priority.
                $definition = $task.Definition
                $definition.Settings.Priority = $priority
                try {
                    $task = $folder.RegisterTaskDefinition($name, $definition, 4, $request.sid, $null, 3, $null)
                } catch {
                    # A slower Worker still delivers. The next start tries again.
                    $priorityRefused = $true
                }
            }
            $null = $task.Run($null)
            $result = Describe $task
            if ($priorityRefused) { $result.priority_refused = $true }
        }
        'remove' {
            if (!$result.registered -or $result.active) {
                $result = @{ failure = 'stop_unverified' }
                break
            }
            $folder.DeleteTask($name, 0)
            $result = @{ registered = $false; active = $false }
        }
        default { throw 'Unknown Scheduler operation' }
    }
}
$result | ConvertTo-Json -Compress
