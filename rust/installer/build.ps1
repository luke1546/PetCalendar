<#
Builds the exe, the installer, the portable exe and the checksums into dist\rust\<kind>.

  .\rust\installer\build.ps1                 # preview: installs beside 4.x, with its own records
  .\rust\installer\build.ps1 -Kind official  # takes over from 4.x: only for the real switch
  .\rust\installer\build.ps1 -Kind qa        # upgrades the QA installation; used by tests\setup.ps1

The version is the one in rust\Cargo.toml. NSIS 3.11 is expected in artifacts\tools\nsis-3.11.
-Profile quick builds faster and makes a slightly bigger exe.
#>
param([ValidateSet('preview','official','qa')][string]$Kind='preview',[string]$Compiler,[string]$Profile='release',[string]$Version)
$ErrorActionPreference='Stop'
$rust=Split-Path $PSScriptRoot -Parent;$root=Split-Path $rust -Parent
if(-not $Compiler){$Compiler=Join-Path $root 'artifacts\tools\nsis-3.11\makensis.exe'}
if(-not (Test-Path -LiteralPath $Compiler)){throw 'NSIS 3.11 compiler is required.'}
. (Join-Path $root 'tools\rust-env.ps1')
if(-not $Version){$Version=[regex]::Match([IO.File]::ReadAllText((Join-Path $rust 'Cargo.toml')),'(?m)^version\s*=\s*"([\d.]+)"').Groups[1].Value}

$target=Join-Path $rust "target\$Kind"
$features=@();if($Kind -ne 'preview'){$features='--features',$Kind}
# Messages about errors name source files: without the folder of whoever builds it.
$triple=($env:RUSTUP_TOOLCHAIN -replace '^stable-','').ToUpper().Replace('-','_')
Set-Item "env:CARGO_TARGET_${triple}_RUSTFLAGS" "--remap-path-prefix=$env:USERPROFILE=~"
Push-Location $rust
try{cargo build -p petcalendar --profile $Profile --target-dir $target --quiet @features;if($LASTEXITCODE -ne 0){throw 'Build failed.'}}finally{Pop-Location}

$out=Join-Path $root "dist\rust\$Kind";$app=Join-Path $out 'app'
New-Item -ItemType Directory -Force $app|Out-Null
Copy-Item (Join-Path $target "$Profile\PetCalendar.exe") $app -Force
foreach($file in 'desktop\EMOJI-LICENSE.md','desktop\FONT-LICENSE.md','rust\installer\LIBRARY-LICENSES.md'){Copy-Item (Join-Path $root $file) $app -Force}
$built=(Get-Item (Join-Path $app 'PetCalendar.exe')).VersionInfo.FileVersion
if($built -ne "$Version.0"){throw "The exe has version $built, expected $Version.0"}

$name=@{preview='PetCalendar-Preview';official='PetCalendar';qa='PetCalendar-QA'}[$Kind]
$setup=Join-Path $out "$name-Setup-$Version.exe";$portable=Join-Path $out "$name-Portable-$Version.exe"
$options=@('/V2',"/DVERSION=$Version","/DAPP_DIRECTORY=$app","/DOUTPUT_FILE=$setup")
if($Kind -eq 'preview'){$options+='/DPREVIEW'};if($Kind -eq 'qa'){$options+='/DQA_BUILD'}
& $Compiler $options (Join-Path $PSScriptRoot 'installer.nsi')
if($LASTEXITCODE -ne 0){throw 'Installer build failed.'}
# Everything is inside the exe, so it is the portable version by itself.
Copy-Item (Join-Path $app 'PetCalendar.exe') $portable -Force
$lines=foreach($file in $setup,$portable){'{0}  {1}' -f (Get-FileHash $file -Algorithm SHA256).Hash.ToLower(),(Split-Path $file -Leaf)}
[IO.File]::WriteAllText((Join-Path $out 'SHA256SUMS.txt'),(($lines -join "`r`n")+"`r`n"))
foreach($file in $setup,$portable){'{0}  {1:N1} MB' -f $file,((Get-Item $file).Length/1MB)}
