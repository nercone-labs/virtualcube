# Puts the cubepci driver into Windows, or takes it out: used by the MSI (as LocalSystem)
# and by install.ps1 (as Administrator).
#   .\driver.ps1 Check     fails, saying what to do, when Windows would not load the driver
#   .\driver.ps1 Install   checks, trusts the build's certificate and adds the driver
#   .\driver.ps1 Remove    removes the driver and the certificate
# -DriverDir names the folder with cubepci.inf and cubepci.cat (driver\ beside this script
# by default).
param(
    [ValidateSet('Check', 'Install', 'Remove')][string]$Action = 'Install',
    [string]$DriverDir = (Join-Path $PSScriptRoot 'driver')
)
$ErrorActionPreference = 'Stop'
$pnputil = Join-Path $env:SystemRoot 'System32\pnputil.exe'
$catalog = Join-Path $DriverDir 'cubepci.cat'
# A self-signed certificate made for each build: Root makes it trusted, TrustedPublisher
# lets the driver install without asking.
$stores = 'Root', 'TrustedPublisher'

# The driver is test-signed until it is attestation-signed by Microsoft, and Windows loads
# test-signed drivers only when it was started with test signing on. Secure Boot keeps
# test signing off, even after `bcdedit /set testsigning on`.
function Assert-TestSigning {
    $options = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control' -Name SystemStartOptions -ErrorAction SilentlyContinue).SystemStartOptions
    if ($options -match 'TESTSIGNING') { return }
    $secureBoot = try { Confirm-SecureBootUEFI } catch { $false }
    $steps = if ($secureBoot) {
        'Secure Boot is on. Shut Windows down, turn Secure Boot off in the machine''s settings in VirtualCUBE (Firmware and security), start it, run "bcdedit /set testsigning on" as Administrator and restart Windows.'
    } else {
        'Run "bcdedit /set testsigning on" as Administrator and restart Windows.'
    }
    throw "The VirtualCUBE driver is test-signed, and Windows loads it only with test signing on. $steps Then install the guest tools again."
}

function Get-Signer {
    if (-not (Test-Path $catalog)) { return $null }
    (Get-AuthenticodeSignature $catalog).SignerCertificate
}

function Set-Trust([System.Security.Cryptography.X509Certificates.X509Certificate2]$cert, [bool]$trusted) {
    foreach ($name in $stores) {
        $store = New-Object Security.Cryptography.X509Certificates.X509Store($name, 'LocalMachine')
        $store.Open('ReadWrite')
        try {
            if ($trusted) { $store.Add($cert) } else { $store.Remove($cert) }
        } finally {
            $store.Close()
        }
    }
}

switch ($Action) {
    'Check' {
        Assert-TestSigning
    }
    'Install' {
        Assert-TestSigning
        $cert = Get-Signer
        if (-not $cert) { throw "$catalog is missing or not signed." }
        Set-Trust $cert $true
        & $pnputil /add-driver (Join-Path $DriverDir 'cubepci.inf') /install
        # 0: done; 259: nothing to update (the same driver is there); 3010: done, restart to finish.
        if ($LASTEXITCODE -notin 0, 259, 3010) { throw "pnputil /add-driver ended with $LASTEXITCODE." }
    }
    'Remove' {
        # pnputil /delete-driver takes the driver store's name of the package (oemNN.inf).
        Get-WindowsDriver -Online | Where-Object { $_.OriginalFileName -like '*\cubepci.inf' } | ForEach-Object {
            & $pnputil /delete-driver $_.Driver /uninstall /force | Out-Null
        }
        $cert = Get-Signer
        if ($cert) { Set-Trust $cert $false }
    }
}
