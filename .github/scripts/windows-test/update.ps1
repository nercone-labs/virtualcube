# Replace the installed Guest Tools with the ones on this CD, without restarting.
$log = 'C:\vcube-test'
Start-Transcript "$log\update.txt"
$here = $PSScriptRoot
foreach ($p in Get-CimInstance Win32_Product -Filter "Name like 'VirtualCUBE%'") {
  $r = Start-Process msiexec -ArgumentList "/x $($p.IdentifyingNumber) /qn /norestart" -Wait -PassThru
  "uninstall $($p.IdentifyingNumber): $($r.ExitCode)"
}
# The MSI trusts the build's certificate itself.
$msi = (Get-ChildItem $here -Filter *.msi | Select-Object -First 1).FullName
$r = Start-Process msiexec -ArgumentList "/i `"$msi`" /qn /norestart /l*v $log\msi-update.log" -Wait -PassThru
"install: $($r.ExitCode)"
Start-Sleep 10
Get-Service CubeAgent | Format-Table -Auto
Get-PnpDevice | Where-Object InstanceId -like *C0BE* | Format-List Status,Problem
& "$env:ProgramFiles\VirtualCUBE\cube-agent.exe" status
Stop-Transcript
