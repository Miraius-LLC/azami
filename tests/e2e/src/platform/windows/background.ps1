function New-E2EHeadlessAction([string]$Script) {
    $console = Join-Path $env:SystemRoot 'System32\conhost.exe'
    $powershell = Join-Path $PSHOME 'powershell.exe'
    $arguments = '--headless "' + $powershell + '" -NoProfile -NonInteractive -File "' + $Script + '"'
    New-ScheduledTaskAction -Execute $console -Argument $arguments -WorkingDirectory (Split-Path -Parent $Script)
}

function Start-E2EBackground([string]$Program, [string]$Arguments, [string]$Directory) {
    $start = [Diagnostics.ProcessStartInfo]::new($Program, $Arguments)
    $start.WorkingDirectory = $Directory
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    [Diagnostics.Process]::Start($start)
}

function Get-E2EDesktop {
    if (-not ('E2EDesktop' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class E2EDesktop {
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static string Foreground() {
        IntPtr hwnd = GetForegroundWindow();
        uint pid;
        GetWindowThreadProcessId(hwnd, out pid);
        if (hwnd == IntPtr.Zero || pid == 0) throw new InvalidOperationException("Foreground window unavailable");
        return String.Format("{0}/{1}", hwnd, pid);
    }
}
'@
    }
    $session = (Get-Process -Id $PID).SessionId
    if ($session -eq 0) { throw 'The desktop check requires an interactive session' }
    $terminals = (Get-Process WindowsTerminal -ErrorAction SilentlyContinue |
        Where-Object SessionId -eq $session | Select-Object -ExpandProperty Id | Sort-Object) -join ','
    "$([E2EDesktop]::Foreground()) WINDOWS_TERMINAL=[$terminals]"
}

function Invoke-E2EDesktopCheck([scriptblock]$Run) {
    $before = Get-E2EDesktop
    try {
        & $Run
    } finally {
        $after = Get-E2EDesktop
        [Console]::WriteLine("DESKTOP_BEFORE=$before DESKTOP_AFTER=$after SAME=$($before -ceq $after)")
        if ($before -cne $after) { throw 'Foreground window or Windows Terminal processes changed' }
    }
}
