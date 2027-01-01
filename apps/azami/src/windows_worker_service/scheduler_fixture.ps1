# Stands in for the Task Scheduler COM object, so the script under test never
# reaches the real one. Registrations and runs are reported on standard error.
$fixture = $env:AZAMI_TEST_SCHEDULER | ConvertFrom-Json

class Repetition { $Interval; $Duration }
class Entry {
    $Type; $Enabled = $true; $UserId; $Delay; $StartBoundary; $EndBoundary
    $Repetition = [Repetition]::new(); $Path; $Arguments; $WorkingDirectory
}
class Entries {
    $Count = 0; $Entry
    [object] Create($type) {
        $this.Count++
        $this.Entry = [Entry]@{ Type = $type }
        return $this.Entry
    }
    [object] Item($index) { return $this.Entry }
}
class Principal { $UserId; $LogonType = 0; $RunLevel = 0 }
# The documented defaults of a definition returned by ITaskService::NewTask.
class Settings {
    $MultipleInstances = 2; $ExecutionTimeLimit = 'PT72H'; $RestartCount = 0
    $AllowDemandStart = $true; $DisallowStartIfOnBatteries = $true
    $StopIfGoingOnBatteries = $true; $Priority = 7
}
class Definition {
    $Principal = [Principal]::new(); $Settings = [Settings]::new()
    $Triggers = [Entries]::new(); $Actions = [Entries]::new()
}
class Task {
    $Definition; $RegisteredPriority; $Enabled = $true; $State = 3; $LastTaskResult = 0
    [object] GetInstances($flags) { return @{ Count = [int]($this.State -eq 4) } }
    [object] Run($arguments) {
        [Console]::Error.WriteLine("run priority=$($this.RegisteredPriority)")
        $this.State = 4
        return $null
    }
}
class Scheduler {
    $Installed; $RefuseRegistration
    [void] Connect() {}
    [object] GetFolder($path) { return $this }
    [object] GetTask($name) {
        if ($null -eq $this.Installed) { throw [IO.FileNotFoundException]::new($name) }
        return $this.Installed
    }
    [object] NewTask($flags) { return [Definition]::new() }
    [object] RegisterTaskDefinition($name, $definition, $flags, $user, $password, $logon, $sddl) {
        [Console]::Error.WriteLine("register flags=$flags priority=$($definition.Settings.Priority)")
        if ($this.RefuseRegistration) { throw 'registration refused' }
        $this.Installed = [Task]@{ Definition = $definition
            RegisteredPriority = $definition.Settings.Priority }
        return $this.Installed
    }
}

$fake = [Scheduler]@{ RefuseRegistration = $fixture.refuse_registration }
if ($null -ne $fixture.priority) {
    $definition = [Definition]::new()
    $definition.Principal = [Principal]@{ UserId = $fixture.sid; LogonType = 3 }
    $definition.Settings = [Settings]@{
        ExecutionTimeLimit = 'PT0S'; DisallowStartIfOnBatteries = $false
        StopIfGoingOnBatteries = $false; Priority = $fixture.priority
    }
    $definition.Triggers.Create(9).UserId = $fixture.sid
    $action = $definition.Actions.Create(0)
    $action.Path = $fixture.executable
    $action.Arguments = 'worker-login'
    $action.WorkingDirectory = $fixture.working_directory
    $fake.Installed = [Task]@{ Definition = $definition
        RegisteredPriority = $fixture.priority; State = $(if ($fixture.active) { 4 } else { 3 }) }
}
function New-Object { $fake }
