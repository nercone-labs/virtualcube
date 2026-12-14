# Installs the VirtualCUBE Guest Tools without the MSI (for Windows editions without
# Windows Installer, or to try a build). Run as Administrator from the folder that holds
# cube-agent.exe and the driver folder (the guest tools CD's windows folder).
#   .\install.ps1            install or update (running it again is harmless)
#   .\install.ps1 -Uninstall remove
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script as Administrator.'
}
$dest = Join-Path $env:ProgramFiles 'VirtualCUBE'
$agent = Join-Path $dest 'cube-agent.exe'
$pnputil = Join-Path $env:SystemRoot 'System32\pnputil.exe'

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

# pnputil /delete-driver takes the driver store's name of the package (oemNN.inf).
function Remove-Driver {
    Get-WindowsDriver -Online | Where-Object { $_.OriginalFileName -like '*\cubepci.inf' } | ForEach-Object {
        & $pnputil /delete-driver $_.Driver /uninstall /force | Out-Null
    }
}

if ($Uninstall) {
    Remove-Agent
    Remove-Driver
    Remove-Item -Recurse -Force $dest -ErrorAction SilentlyContinue
    Write-Host 'VirtualCUBE Guest Tools removed.'
    return
}

$here = $PSScriptRoot
Remove-Agent
New-Item -ItemType Directory -Force -Path (Join-Path $dest 'driver') | Out-Null
Copy-Item (Join-Path $here 'cube-agent.exe') $dest -Force
Copy-Item (Join-Path $here 'driver\*') (Join-Path $dest 'driver') -Force
& $pnputil /add-driver (Join-Path $dest 'driver\cubepci.inf') /install
# 0: done; 259: nothing to update (the same driver is there); 3010: done, reboot to finish.
if ($LASTEXITCODE -notin 0, 259, 3010) { Write-Warning "pnputil /add-driver ended with $LASTEXITCODE" }
& $agent install
if ($LASTEXITCODE -ne 0) { throw "cube-agent install ended with $LASTEXITCODE" }
Write-Host 'VirtualCUBE Guest Tools installed.'
