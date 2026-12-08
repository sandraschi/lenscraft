# Install or start LensCraft mobile server (port 11265) persistently on Goliath.
# Uses NSSM if installed and elevated; otherwise registers a per-user Windows Scheduled Task.
param(
    [int]$Port = 11265,
    [switch]$Release
)
$ErrorActionPreference = 'Stop'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$ProfileDir = if ($Release) { "release" } else { "debug" }
$Exe = Join-Path $RepoRoot "target\$ProfileDir\lenscraft-mcp.exe"

Write-Host "Building lenscraft-mcp ($ProfileDir)..."
$buildArgs = @("build", "--manifest-path", (Join-Path $RepoRoot "Cargo.toml"), "-p", "lenscraft-mcp")
if ($Release) { $buildArgs += "--release" }
& cargo @buildArgs

if (-not (Test-Path $Exe)) { throw "Expected binary not found: $Exe" }

$nssm = Get-Command nssm -ErrorAction SilentlyContinue
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if ($nssm -and $isAdmin) {
    $svc = "lenscraft-server"
    $existing = Get-Service -Name $svc -ErrorAction SilentlyContinue
    if ($existing) {
        & sc.exe stop $svc | Out-Null
        Start-Sleep -Seconds 1
    } else {
        & nssm install $svc $Exe "serve --host 127.0.0.1 --port $Port"
    }
    & nssm set $svc AppDirectory $RepoRoot
    & nssm set $svc Start SERVICE_AUTO_START
    & sc.exe start $svc | Out-Null
    Write-Host "NSSM service '$svc' started on http://127.0.0.1:$Port"
} else {
    $taskName = "LensCraftServer"
    $action = New-ScheduledTaskAction -Execute $Exe -Argument "serve --host 127.0.0.1 --port $Port" -WorkingDirectory $RepoRoot
    $trigger = New-ScheduledTaskTrigger -AtLogOn
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName
    Write-Host "Scheduled task '$taskName' registered and started on http://127.0.0.1:$Port"
}

& (Join-Path $PSScriptRoot "tailscale-serve.ps1") -Port $Port
