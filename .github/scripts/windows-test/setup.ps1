# VirtualCUBE Windows guest test: turn test signing on and restart, then, started again at
# boot, install the Guest Tools MSI (which refuses to install until Windows runs with test
# signing on, and trusts the CI test certificate itself). Logs to C:\vcube-test.
$ErrorActionPreference = 'Continue'
$log = 'C:\vcube-test'; New-Item -ItemType Directory -Force $log | Out-Null
$here = $PSScriptRoot
$task = 'VirtualCUBE test setup'
$options = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control').SystemStartOptions

if ($options -notmatch 'TESTSIGNING') {
  Start-Transcript "$log\setup.txt"
  bcdedit /set testsigning on
  # Once more after the restart, as SYSTEM, finding this CD as autounattend.xml does.
  $command = "Get-Volume | Where-Object FileSystemLabel -eq 'VCUBETEST' | ForEach-Object { & (`$_.DriveLetter + ':\setup.ps1') }"
  $action = New-ScheduledTaskAction -Execute powershell.exe -Argument "-NoProfile -ExecutionPolicy Bypass -Command `"$command`""
  Register-ScheduledTask -TaskName $task -Action $action -Trigger (New-ScheduledTaskTrigger -AtStartup) -User SYSTEM -RunLevel Highest -Force | Out-Null
  Stop-Transcript
  shutdown /r /t 10
  return
}

Start-Transcript "$log\setup-2.txt"
Unregister-ScheduledTask -TaskName $task -Confirm:$false -ErrorAction SilentlyContinue
Get-AuthenticodeSignature "$here\driver\cubepci.cat" | Format-List | Out-String | Write-Host
$msi = Get-ChildItem $here -Filter *.msi | Select-Object -First 1
$p = Start-Process msiexec.exe -ArgumentList "/i `"$($msi.FullName)`" /qn /l*v $log\msi.log" -Wait -PassThru
"msiexec exit code: $($p.ExitCode)" | Write-Host
pnputil /enum-drivers | Out-File "$log\drivers.txt"
Get-Service CubeAgent -ErrorAction SilentlyContinue | Format-List | Out-String | Write-Host
Stop-Transcript
