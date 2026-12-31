# Puts the Rust toolchain on PATH for this PowerShell session:  . .\tools\rust-env.ps1 [-Gnu]
# Uses the MSVC build tools (or Visual Studio) when they are installed, otherwise the GNU/LLVM toolchain (llvm-mingw).
param([switch]$Gnu)
$rustTools=$env:ProgramFiles,${env:ProgramFiles(x86)}|ForEach-Object{Join-Path $_ 'Microsoft Visual Studio\*\*\VC\Tools\MSVC\*\bin\Hostx64\x64\link.exe'}
$rustSdk=Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\Lib\*\um\x64\kernel32.lib'
$rustMsvc=-not $Gnu -and ((Test-Path $rustTools) -contains $true) -and (Test-Path $rustSdk)
$rustPaths=@(Join-Path $env:USERPROFILE '.cargo\bin')
if(-not $rustMsvc){$rustPaths+=Join-Path $env:LOCALAPPDATA 'Programs\llvm-mingw\bin'}
foreach($rustPath in $rustPaths){
    if(-not (Test-Path $rustPath)){throw "Missing $rustPath (install rustup, and either the MSVC build tools or llvm-mingw from github.com/mstorsjo/llvm-mingw)."}
    if(($env:PATH -split ';') -notcontains $rustPath){$env:PATH="$rustPath;$env:PATH"}
}
$env:RUSTUP_TOOLCHAIN=if($rustMsvc){'stable-x86_64-pc-windows-msvc'}else{'stable-x86_64-pc-windows-gnullvm'}