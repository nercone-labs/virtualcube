# VirtualCUBE Windows guest test: test signing, trust the CI test certificate, install the
# Guest Tools MSI, reboot. Logs to C:\vcube-test.
$ErrorActionPreference = 'Continue'
$log = 'C:\vcube-test'; New-Item -ItemType Directory -Force $log | Out-Null
Start-Transcript "$log\setup.txt"
$here = $PSScriptRoot
bcdedit /set testsigning on
$sig = Get-AuthenticodeSignature "$here\driver\cubepci.cat"
$sig | Format-List | Out-String | Write-Host
$cert = $sig.SignerCertificate
if ($cert) {
  foreach ($store in 'Root', 'TrustedPublisher') {
    $s = New-Object System.Security.Cryptography.X509Certificates.X509Store($store, 'LocalMachine')
    $s.Open('ReadWrite'); $s.Add($cert); $s.Close()
  }
}
$msi = Get-ChildItem $here -Filter *.msi | Select-Object -First 1
$p = Start-Process msiexec.exe -ArgumentList "/i `"$($msi.FullName)`" /qn /l*v $log\msi.log" -Wait -PassThru
"msiexec exit code: $($p.ExitCode)" | Write-Host
pnputil /enum-drivers | Out-File "$log\drivers.txt"
Get-Service CubeAgent -ErrorAction SilentlyContinue | Format-List | Out-String | Write-Host
Stop-Transcript
shutdown /r /t 10
