# Installs the VirtualCUBE Guest Tools without the MSI (for Windows editions without
# Windows Installer, or to try a build). Run as Administrator from the folder that holds
# cube-agent.exe and the driver folder (the guest tools CD's windows folder).
#   .\install.ps1            install or update
#   .\install.ps1 -Uninstall remove
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script as Administrator.'
}
$dest = Join-Path $env:ProgramFiles 'VirtualCUBE'
$agent = Join-Path $dest 'cube-agent.exe'

if ($Uninstall) {
    if (Test-Path $agent) { & $agent uninstall }
    pnputil.exe /delete-driver cubepci.inf /uninstall /force | Out-Null
    Remove-Item -Recurse -Force $dest -ErrorAction SilentlyContinue
    Write-Host 'VirtualCUBE Guest Tools removed.'
    return
}

$here = $PSScriptRoot
New-Item -ItemType Directory -Force -Path (Join-Path $dest 'driver') | Out-Null
if (Get-Service CubeAgent -ErrorAction SilentlyContinue) { & $agent uninstall; Start-Sleep 2 }
Copy-Item (Join-Path $here 'cube-agent.exe') $dest -Force
Copy-Item (Join-Path $here 'driver\*') (Join-Path $dest 'driver') -Force
pnputil.exe /add-driver (Join-Path $dest 'driver\cubepci.inf') /install
& $agent install
Write-Host 'VirtualCUBE Guest Tools installed.'
