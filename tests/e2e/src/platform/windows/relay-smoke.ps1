param(
    [Parameter(Mandatory=$true)][string]$Peer,
    [Parameter(Mandatory=$true)][string]$Cli,
    [Parameter(Mandatory=$true)][string]$Root
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'background.ps1')
$log = Join-Path $Root 'relay-smoke.log'
$status = 1
try {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = [Security.Principal.WindowsPrincipal]::new($identity)
    if ((Get-Process -Id $PID).SessionId -eq 0 -or
        $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'Expected a limited interactive session'
    }
    $relayHash = (Get-FileHash -LiteralPath $Peer).Hash
    $cliHash = (Get-FileHash -LiteralPath $Cli).Hash
    Add-Content -LiteralPath $log -Encoding UTF8 -Value "RELAY_SHA256=$relayHash CLI_SHA256=$cliHash"
    foreach ($run in 1..5) {
        $request = Join-Path $Root "request-$run.json"
        $evidence = Join-Path $Root "relay-$run"
        $json = @{ program = $Cli; arguments = @('--version'); body = $null } | ConvertTo-Json -Compress
        [IO.File]::WriteAllText($request, $json, [Text.UTF8Encoding]::new($false))
        $timer = [Diagnostics.Stopwatch]::StartNew()
        Invoke-E2ERelay $Peer $request $evidence ([DateTimeOffset]::UtcNow.AddSeconds(10)) $log
        $code = Get-Content -LiteralPath (Join-Path $evidence 'exit') -Raw
        $version = (Get-Content -LiteralPath (Join-Path $evidence 'stdout') -Raw).Trim()
        Add-Content -LiteralPath $log -Encoding UTF8 -Value "RUN=$run CLI_EXIT=$code MS=$($timer.ElapsedMilliseconds) VERSION=$version"
        if ($code -ne '0' -or -not $version.StartsWith('azami ')) {
            throw "Unexpected response from azami --version in run $run"
        }
    }
    $status = 0
} catch {
    Add-Content -LiteralPath $log -Encoding UTF8 -Value "ERROR=$($_.Exception.Message)"
} finally {
    Set-Content -LiteralPath (Join-Path $Root 'relay-smoke.exit') -Encoding ASCII -Value $status
}
exit $status
