param(
    [Parameter(Mandatory)]
    [string] $Executable
)

$ErrorActionPreference = 'Stop'
$executablePath = (Resolve-Path -LiteralPath $Executable).Path
$scratch = Join-Path ([System.IO.Path]::GetTempPath()) "degenview-nex-smoke-$([guid]::NewGuid())"
New-Item -ItemType Directory -Path $scratch | Out-Null

# Isolate even when this is run on a workstation with DegenView already installed.
$profileEnvironment = @{
    APPDATA = $scratch
    LOCALAPPDATA = $scratch
    DEGENVIEW_CACHE_DIR = (Join-Path $scratch 'cache')
    DEGENVIEW_NO_KEYCHAIN = '1'
}
$previousEnvironment = @{}
foreach ($name in $profileEnvironment.Keys) {
    $previousEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, $profileEnvironment[$name], 'Process')
}

$startup = Join-Path $scratch 'es.nico.degenview/startup.log'
$crash = Join-Path $scratch 'es.nico.degenview/crash.log'
$process = $null
try {
    $process = Start-Process -FilePath $executablePath -WindowStyle Hidden -PassThru
    $drawn = $false
    $deadline = (Get-Date).AddSeconds(90)
    while ((Get-Date) -lt $deadline -and -not $process.HasExited) {
        if ((Test-Path -LiteralPath $startup) -and
            (Select-String -LiteralPath $startup -Pattern 'first frame presented' -Quiet)) {
            $drawn = $true
            break
        }
        Start-Sleep -Seconds 1
    }
    if (-not $drawn) {
        throw 'DegenView did not present a first frame.'
    }
    Start-Sleep -Seconds 15
    $process.Refresh()
    if ($process.HasExited -or (Test-Path -LiteralPath $crash)) {
        throw 'DegenView crashed during startup.'
    }
    Write-Host 'DegenView presented a frame and stayed running.'
} finally {
    if ($process -and -not $process.HasExited) {
        Stop-Process -Id $process.Id
    }
    foreach ($path in @($startup, $crash)) {
        if (Test-Path -LiteralPath $path) { Get-Content -LiteralPath $path }
    }
    foreach ($name in $previousEnvironment.Keys) {
        [Environment]::SetEnvironmentVariable($name, $previousEnvironment[$name], 'Process')
    }
}
