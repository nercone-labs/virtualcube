# Installs the VirtualCUBE Guest Tools without the MSI (for Windows editions without
# Windows Installer, or to try a build). Run as Administrator from the folder that holds
# cube-agent.exe, driver.ps1 and the driver folder (the guest tools CD's windows folder).
#   .\install.ps1            install or update (running it again is harmless)
#   .\install.ps1 -Uninstall remove
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script as Administrator.'
}
$dest = Join-Path $env:ProgramFiles 'VirtualCUBE'
$agent = Join-Path $dest 'cube-agent.exe'

# Stops and removes the agent's service, and waits until its processes (the service and its
# session helper) are gone, so that their files can be replaced.
function Remove-Agent {
    $service = Get-Service CubeAgent -ErrorAction SilentlyContinue
    if ($service) {
        if ($service.Status -ne 'Stopped') { Stop-Service CubeAgent -Force -ErrorAction SilentlyContinue }
        if (Test-Path $agent) { & $agent uninstall } else { sc.exe delete CubeAgent | Out-Null }
    }
    Get-Process cube-agent -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $agent } | Stop-Process -Force -ErrorAction SilentlyContinue
    for ($i = 0; $i -lt 50 -and (Get-Process cube-agent -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $agent }); $i++) {
        Start-Sleep -Milliseconds 100
    }
}

# The driver and the certificate of the build that is installed.
function Remove-Driver {
    & (Join-Path $PSScriptRoot 'driver.ps1') Remove -DriverDir (Join-Path $dest 'driver')
}

if ($Uninstall) {
    Remove-Agent
    Remove-Driver
    Remove-Item -Recurse -Force $dest -ErrorAction SilentlyContinue
    Write-Host 'VirtualCUBE Guest Tools removed.'
    return
}

$here = $PSScriptRoot
# Before anything changes: without test signing the driver would not load.
& (Join-Path $here 'driver.ps1') Check
Remove-Agent
# An earlier build's driver and certificate.
if (Test-Path (Join-Path $dest 'driver')) { Remove-Driver }
New-Item -ItemType Directory -Force -Path (Join-Path $dest 'driver') | Out-Null
Copy-Item (Join-Path $here 'cube-agent.exe'), (Join-Path $here 'driver.ps1') $dest -Force
Copy-Item (Join-Path $here 'driver\*') (Join-Path $dest 'driver') -Force
& (Join-Path $dest 'driver.ps1') Install
& $agent install
if ($LASTEXITCODE -ne 0) { throw "cube-agent install ended with $LASTEXITCODE" }
Write-Host 'VirtualCUBE Guest Tools installed.'
