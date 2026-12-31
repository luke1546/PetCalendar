<#
Installs an older version (4.x or 5.x), lets it be updated to this version, goes back, and removes it:
with the QA names, a data folder of its own and never the calendar in use. For a moment "펫 캘린더 QA" shortcuts are on the desktop.

  .\rust\tests\setup.ps1 -Old <older QA installer> -New <dist\rust\qa\PetCalendar-QA-Setup-<version>.exe>
#>
param([Parameter(Mandatory=$true)][string]$Old,[Parameter(Mandatory=$true)][string]$New)
$ErrorActionPreference='Stop'
$key='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PetCalendarDesktopQA'
if(Test-Path $key){throw 'A QA installation exists already. Remove it first.'}
$work=Join-Path $env:TEMP ('petcalendar-setup-'+[Guid]::NewGuid().ToString('N'))
$data=Join-Path $work 'data';$app=Join-Path $work 'app';$exe=Join-Path $app 'PetCalendar.exe'
New-Item -ItemType Directory $data|Out-Null
$checks=0
function Check($ok,$name){if(-not $ok){throw "FAIL $name"};Write-Output "PASS $name";$script:checks++}
function Invoke-Setup($file,$arguments){$p=Start-Process $file -ArgumentList $arguments -PassThru;if(-not $p.WaitForExit(90000)){$p.Kill();throw "$file did not finish"};$p.ExitCode}
function Get-Running{(Get-CimInstance Win32_Process -Filter "Name='PetCalendar.exe'"|Where-Object{$_.ExecutablePath -eq $exe})}
function Wait-For($what,[scriptblock]$test){for($i=0;$i -lt 100;$i++){if(& $test){return $true};Start-Sleep -Milliseconds 100};Write-Host "waited for $what";$false}
function Stop-Calendar{$p=Start-Process $exe -ArgumentList '--control','exit','--data-dir',"`"$data`"" -PassThru;$null=$p.WaitForExit(10000);$null=Wait-For 'the exit' {@(Get-Running).Count -eq 0}}
$links=@('Desktop','Startup'|ForEach-Object{Join-Path ([Environment]::GetFolderPath($_)) '펫 캘린더 QA.lnk'})
$links+=Join-Path ([Environment]::GetFolderPath('Programs')) '펫 캘린더 QA\펫 캘린더 QA.lnk'
$utf8=New-Object Text.UTF8Encoding $false
$calendar=Join-Path $data 'calendar.json'
[IO.File]::WriteAllText((Join-Path $data 'ui-state.json'),'{"quickTourDone":true,"hotkeyMoved":true}',$utf8)
[IO.File]::WriteAllText((Join-Path $data 'pets.json'),'{"enabled":false,"allowEmpty":true,"pets":[]}',$utf8)
try{
  $before=(Get-Item $Old).VersionInfo.FileVersion -replace '\.0$'
  Check ((Invoke-Setup $Old "/S /DATA=$data /D=$app") -eq 0) "$before installs"
  $info=Get-ItemProperty $key
  Check ($info.DisplayVersion -eq $before -and $info.InstallLocation -eq $app -and $info.DataDir -eq $data) 'it is registered'
  Start-Process $exe -ArgumentList '--data-dir',"`"$data`""
  Check (Wait-For 'calendar.json' {Test-Path $calendar}) "$before runs and writes its records"
  Start-Sleep -Milliseconds 800
  $records=[IO.File]::ReadAllText($calendar)

  # What the button 지금 업데이트 of 4.1.4 and later does, while the calendar is open.
  Check ((Invoke-Setup $New '/S /UPDATE=1') -eq 0) 'the update installs over the running calendar'
  $info=Get-ItemProperty $key
  Check ($info.DisplayVersion -ne $before -and (Get-Item $exe).VersionInfo.FileVersion -eq "$($info.DisplayVersion).0") "it is now $($info.DisplayVersion)"
  Check (Wait-For 'the calendar' {@(Get-Running).Count -ge 1}) 'the new calendar opens by itself'
  Check (-not (Test-Path (Join-Path $app 'RemovePetCalendar.exe')) -and -not (Test-Path (Join-Path $app 'PetCalendar.exe.config')) -and -not (Test-Path (Join-Path $app '.install-staging'))) 'files of 4.x are gone'
  Check (@(Get-ChildItem (Join-Path $data 'backups') -Filter 'calendar-upgrade-*.json').Count -ge 1) 'the records were copied first'
  Check ([IO.File]::ReadAllText($calendar) -eq $records) 'the records are unchanged'
  Check (@($links|Where-Object{Test-Path $_}).Count -eq 3) 'the shortcuts are still there'
  Check ((Invoke-Setup $New '/S /UPDATE=1') -eq 1) 'the same version is not an update'

  Stop-Calendar
  Check ((Invoke-Setup $Old "/S /DATA=$data /D=$app") -eq 0 -and (Get-ItemProperty $key).DisplayVersion -eq $before) "going back to $before installs"
  Start-Process $exe -ArgumentList '--data-dir',"`"$data`""
  Check (Wait-For 'the calendar' {@(Get-Running).Count -ge 1}) "$before runs again"
  Start-Sleep -Milliseconds 1500
  Check (@(Get-Running).Count -ge 1) 'it stays open'
  Check ([IO.File]::ReadAllText($calendar) -eq $records) 'with the same records'

  Check ((Invoke-Setup $New '/S /UPDATE=1') -eq 0) 'the update installs once more'
  $null=Wait-For 'the calendar' {@(Get-Running).Count -ge 1}
  Check ((Invoke-Setup $exe '--uninstall /S') -eq 0) 'removing works while it runs'
  Check (-not (Test-Path $key) -and -not (Test-Path $app)) 'the program and its entry are gone'
  Check (@($links|Where-Object{Test-Path $_}).Count -eq 0) 'the shortcuts are gone'
  Check ([IO.File]::ReadAllText($calendar) -eq $records) 'the records stay'
  Write-Output "PASS: $checks setup checks"
}finally{
  if(Test-Path $exe){Stop-Calendar}
  Get-Running|ForEach-Object{Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue}
  Remove-Item $links -Force -ErrorAction SilentlyContinue
  Remove-Item (Split-Path $links[2]) -ErrorAction SilentlyContinue
  if(Test-Path $key){Remove-Item $key -Recurse}
  Start-Sleep -Milliseconds 300;Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
