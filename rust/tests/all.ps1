<#
Every automated check of 5.x in one command. tools\release.ps1 runs exactly this before it commits.

  .\rust\tests\all.ps1                       # builds a QA version quickly, then checks it
  .\rust\tests\all.ps1 -Qa dist\rust\qa      # checks what build.ps1 -Kind qa has made

Windows of the calendar open and close meanwhile, with data folders of their own; the calendar in use is
left alone. Prints one line per suite and exits 1 if any failed. A test that is not listed here never runs.
The 4.x to update from is built once from desktop\ into dist\old-4.x.
#>
param([string]$Qa)
$ErrorActionPreference='Stop'
$rust=Split-Path $PSScriptRoot -Parent;$root=Split-Path $rust -Parent
Set-Location $root
. .\tools\rust-env.ps1
$version=[regex]::Match([IO.File]::ReadAllText("$rust\Cargo.toml"),'(?m)^version\s*=\s*"([\d.]+)"').Groups[1].Value
$logs=Join-Path $env:TEMP ('petcalendar-checks-'+[Guid]::NewGuid().ToString('N'));New-Item -ItemType Directory $logs|Out-Null
$failed=$false
# cmd joins the two streams: PowerShell 5.1 would turn what a program writes to stderr into errors.
function Invoke-Suite($name,$command,$counts){
    $log=Join-Path $logs 'suite.txt'
    cmd /d /c "$command > `"$log`" 2>&1";$code=$LASTEXITCODE
    $text=[IO.File]::ReadAllText($log)
    $passed=0;foreach($m in [regex]::Matches($text,$counts)){$passed+=[int]$m.Groups[1].Value}
    if($code -ne 0 -or $passed -eq 0){$script:failed=$true;Write-Output "$name FAILED`n$($text.Substring([Math]::Max(0,$text.Length-3000)))"}
    else{Write-Output "${name}: $passed passed"}
}
$ps='powershell -NoProfile -ExecutionPolicy Bypass -File'
try{
    if(-not $Qa){
        $Qa='dist\rust\qa'
        cmd /d /c "$ps rust\installer\build.ps1 -Kind qa -Profile quick > `"$logs\build.txt`" 2>&1"
        if($LASTEXITCODE -ne 0){Write-Output "BUILD FAILED`n$([IO.File]::ReadAllText("$logs\build.txt"))";exit 1}
    }
    $Qa=(Resolve-Path $Qa).Path
    $exe=Join-Path $Qa 'app\PetCalendar.exe';$new=Join-Path $Qa "PetCalendar-QA-Setup-$version.exe"
    foreach($file in $exe,$new){if(-not (Test-Path $file)){Write-Output "Missing $file";exit 1}}

    $old='dist\old-4.x\app\PetCalendar.exe';$oldSetup='dist\old-4.x\PetCalendar-QA-Setup-4.x.exe'
    if(-not (Test-Path $old) -or -not (Test-Path $oldSetup)){
        cmd /d /c "$ps desktop\build.ps1 -OutputDirectory dist\old-4.x\app > `"$logs\old.txt`" 2>&1 && $ps desktop\package.ps1 -Qa -AppDirectory dist\old-4.x\app -OutputFile $oldSetup >> `"$logs\old.txt`" 2>&1"
        if($LASTEXITCODE -ne 0){Write-Output "BUILD OF 4.x FAILED`n$([IO.File]::ReadAllText("$logs\old.txt"))";exit 1}
    }

    Invoke-Suite 'rust format' "cargo fmt --manifest-path rust\Cargo.toml --all --check && echo ok 1" 'ok (\d+)'
    Invoke-Suite 'rust tests' "cargo test --manifest-path rust\Cargo.toml --target-dir rust\target --profile quick" '(?m)^test result: ok\. (\d+) passed'
    $env:PETCALENDAR_EXE=$exe
    # One file at a time: the windows would cover each other.
    foreach($test in Get-ChildItem rust\tests\ui -Filter *.test.mjs){
        Invoke-Suite "windows: $($test.Name -replace '\.test\.mjs$')" "node --test --test-reporter=tap rust\tests\ui\$($test.Name)" '(?m)^# pass (\d+)'
    }
    Invoke-Suite '4.x data there and back' "node tests\legacy-parity\roundtrip.mjs `"$old`" `"$exe`" && echo ok 1" '(?m)^ok (\d+)'
    Invoke-Suite 'update from 4.x' "$ps rust\tests\setup.ps1 -Old $oldSetup -New `"$new`"" 'PASS: (\d+) setup checks'
    # The 5.x before this one, when its QA installer is still here.
    $last=Get-ChildItem dist\rust\qa -Filter 'PetCalendar-QA-Setup-*.exe' -ErrorAction SilentlyContinue|
        Where-Object{$_.BaseName -match '-(\d+\.\d+\.\d+)$' -and [version]$Matches[1] -lt [version]$version}|
        Sort-Object{[version]($_.BaseName -replace '^.*-')}|Select-Object -Last 1
    if($last){Invoke-Suite "update from $($last.BaseName -replace '^.*-')" "$ps rust\tests\setup.ps1 -Old `"$($last.FullName)`" -New `"$new`"" 'PASS: (\d+) setup checks'}
    else{Write-Output 'update from the last 5.x: SKIPPED, its QA installer is not in dist\rust\qa'}
}finally{Remove-Item $logs -Recurse -Force -ErrorAction SilentlyContinue}
if($failed){exit 1}
exit 0
