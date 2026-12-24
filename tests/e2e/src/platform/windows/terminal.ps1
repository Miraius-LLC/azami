param([Parameter(Mandatory=$true)][string]$LaunchPath)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$control = [IO.StreamReader]::new([Console]::OpenStandardInput(), [Text.Encoding]::UTF8)

Add-Type -Path (Join-Path $PSScriptRoot 'terminal.cs')
$launch = Get-Content -LiteralPath $LaunchPath -Encoding UTF8 -Raw | ConvertFrom-Json
$terminal = [PrivateTerminal]::new(
    [string]$launch.program, [string[]]@($launch.arguments),
    [string]$launch.directory, [string]$launch.output
)
try {
    [Console]::WriteLine((@{ pid = $terminal.Pid } | ConvertTo-Json -Compress))
    $terminal.ReportOutput()
    while ($null -ne ($line = $control.ReadLine())) {
        $request = ConvertFrom-Json -InputObject $line
        if ($request.stop -eq $true) { break }
        $terminal.Submit([string]$request.input)
    }
} finally {
    $terminal.Dispose()
}
