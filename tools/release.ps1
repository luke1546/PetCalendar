<#
One-shot release of 5.x (Rust): version bump, release build, every check, checksums, commit, tag, push,
GitHub release.

  .\tools\release.ps1 -Version 5.0.1 -Title "quieter toy dialogue"             # full release
  .\tools\release.ps1 -Version 5.0.1 -Title "..." -DryRun                      # builds and checks only
  .\tools\release.ps1 -Version 5.0.1 -Title "..." -Add rust\app\src\new.rs     # also commit new (untracked) files

Release notes must already exist at docs\releases\v<Version>.md (Korean, user-facing).
Tracked files that changed are committed automatically; new files need -Add.
Until the commit, any failure (and a dry run) puts the version files back as they were.
#>
param(
    [Parameter(Mandatory=$true)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory=$true)][string]$Title,
    [string[]]$Add=@(),
    [switch]$DryRun,
    [switch]$SkipTests
)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot -Parent
Set-Location $root
$started=Get-Date
function Step($text){Write-Host ("[{0,5:N0}s] {1}" -f ((Get-Date)-$started).TotalSeconds,$text) -ForegroundColor Cyan}
# Windows PowerShell turns git's stderr warnings (e.g. CRLF notices) into errors; judge by exit code only.
function RunGit{$saved=$ErrorActionPreference;$ErrorActionPreference='Continue';try{$o=& git.exe @args 2>&1|Out-String;if($LASTEXITCODE -ne 0){throw "git $($args -join ' ') failed: $o"}}finally{$ErrorActionPreference=$saved}}

# ---- What can be known before building ----
$tag="v$Version";$assetNames="PetCalendar-Setup-$Version.exe","PetCalendar-Portable-$Version.exe"
$notes="docs\releases\$tag.md"
if(Test-Path $notes){
    $text=[IO.File]::ReadAllText((Join-Path $root $notes))
    foreach($name in $assetNames){if(-not $text.Contains($name)){throw "$notes does not mention $name"}}
}elseif($DryRun){Write-Host "No $notes yet: a real release needs it."}
else{throw "Write the release notes first: $notes"}
foreach($file in $Add){if(-not (Test-Path $file)){throw "-Add: $file does not exist"}}
$gh=(Get-Command gh -ErrorAction SilentlyContinue).Source
if(-not $gh){$gh=Join-Path $env:ProgramFiles 'GitHub CLI\gh.exe'}
if(-not (Test-Path $gh)){throw 'GitHub CLI (gh) was not found.'}
RunGit fetch -q --tags origin
if(git tag --list $tag){throw "Tag $tag already exists."}
$newest=git tag --list 'v*'|Where-Object{$_ -match '^v\d+\.\d+\.\d+$'}|ForEach-Object{[version]$_.Substring(1)}|Sort-Object|Select-Object -Last 1
if($newest -and [version]$Version -le $newest){throw "$Version is not newer than $newest, so nobody would be offered it."}
$branch=(git rev-parse --abbrev-ref HEAD).Trim()
if([int](git rev-list --count HEAD..origin/main) -ne 0){throw 'origin/main has commits this branch lacks. Merge it first.'}
# Commits carry GitHub's no-reply address, never the private one git may be configured with.
$login=& $gh api user --jq '.login';if($LASTEXITCODE -ne 0 -or -not $login){throw 'gh is not signed in.'}
$id=& $gh api user --jq '.id'
$identity='-c',"user.name=$login",'-c',"user.email=$id+$login@users.noreply.github.com"

$versionFiles='rust\Cargo.toml','rust\Cargo.lock','rust\app\app.manifest','README.md'
$before=@{};foreach($file in $versionFiles){$before[$file]=[IO.File]::ReadAllBytes((Join-Path $root $file))}
$builds=@();$committing=$false
try{
    Step "Bumping version to $Version"
    function Bump($path,$pattern,$replacement){
        $full=Join-Path $root $path;$text=[IO.File]::ReadAllText($full)
        if([regex]::Matches($text,$pattern).Count -ne 1){throw "Expected the version exactly once in $path"}
        $bytes=$before[$path];$bom=$bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
        [IO.File]::WriteAllText($full,[regex]::Replace($text,$pattern,$replacement),(New-Object Text.UTF8Encoding $bom))
    }
    Bump 'rust\Cargo.toml' '(?m)^(version = ")[\d.]+(")' "`${1}$Version`${2}"
    Bump 'rust\app\app.manifest' '(<assemblyIdentity version=")[\d.]+(" name="PetCalendar\.Desktop")' "`${1}$Version.0`${2}"
    Bump 'README.md' '(\*\*v)\d+\.\d+\.\d+(\*\*)' "`${1}$Version`${2}"
    # Cargo.lock names the version too. Before the builds, so that they do not both write it.
    . .\tools\rust-env.ps1
    cargo update --quiet --offline --workspace --manifest-path rust\Cargo.toml
    if($LASTEXITCODE -ne 0){throw 'cargo could not update Cargo.lock.'}

    # The QA build is the same program under names of its own, so that the checks can install it.
    $kinds=@('official');if(-not $SkipTests){$kinds+='qa'}
    Step "Building $($kinds -join ' and ')"
    New-Item -ItemType Directory -Force dist|Out-Null
    foreach($kind in $kinds){
        $p=Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','rust\installer\build.ps1','-Kind',$kind -WorkingDirectory $root -WindowStyle Hidden -PassThru -RedirectStandardOutput "dist\build-$kind.txt" -RedirectStandardError "dist\build-$kind-errors.txt"
        $null=$p.Handle   # without this ExitCode stays empty
        $builds+=[pscustomobject]@{Kind=$kind;Process=$p}
    }
    foreach($build in $builds){
        $build.Process.WaitForExit()
        if($build.Process.ExitCode -ne 0){throw "The $($build.Kind) build failed:`n$(Get-Content "dist\build-$($build.Kind).txt","dist\build-$($build.Kind)-errors.txt" -Tail 30|Out-String)"}
    }
    $out='dist\rust\official';$assets=$assetNames|ForEach-Object{Join-Path $out $_}
    foreach($file in @("$out\app\PetCalendar.exe")+$assets){
        $found=(Get-Item $file).VersionInfo.FileVersion
        if($found -ne "$Version.0"){throw "$file has version $found, expected $Version.0"}
    }
    # The program must not carry the name of whoever built it.
    $bytes=[IO.File]::ReadAllBytes((Join-Path $root "$out\app\PetCalendar.exe"));$latin=[Text.Encoding]::GetEncoding(28591);$inside=$latin.GetString($bytes)
    foreach($encoding in [Text.Encoding]::UTF8,[Text.Encoding]::Unicode){
        if($inside.IndexOf($latin.GetString($encoding.GetBytes($env:USERPROFILE)),[StringComparison]::OrdinalIgnoreCase) -ge 0){throw 'The exe contains the path of your user folder.'}
    }

    if($SkipTests){Step 'Skipping the checks'}
    else{
        Step 'Checking (calendar windows open and close meanwhile)'
        powershell -NoProfile -ExecutionPolicy Bypass -File rust\tests\all.ps1 -Qa dist\rust\qa|ForEach-Object{Write-Host "  $_"}
        if($LASTEXITCODE -ne 0){throw 'Checks failed. Nothing was committed or published.'}
    }
    $sizes=($assets|ForEach-Object{'{0} {1:N1}MB' -f (Split-Path $_ -Leaf),((Get-Item $_).Length/1MB)}) -join ', '
    if($DryRun){Step "Dry run done ($sizes). Nothing was committed or pushed.";return}

    Step "Committing and tagging $tag"
    $committing=$true
    RunGit add -u
    RunGit add -- $notes
    foreach($file in $Add){RunGit add -- $file}
    git diff --cached --stat|ForEach-Object{Write-Host "  $_"}
    # From a file, because quotes in an argument would get lost.
    $message=Join-Path $root 'dist\commit-message.txt'
    [IO.File]::WriteAllText($message,"Release ${tag}: $Title`n`nCo-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`n",(New-Object Text.UTF8Encoding $false))
    RunGit @identity commit -q -F $message
    RunGit tag $tag
}finally{
    foreach($build in $builds){if(-not $build.Process.HasExited){taskkill /T /F /PID $build.Process.Id|Out-Null}}
    if(-not $committing){foreach($file in $versionFiles){[IO.File]::WriteAllBytes((Join-Path $root $file),$before[$file])}}
}

Step "Pushing $branch, main and $tag"
RunGit push -q origin $branch
if($branch -ne 'main'){RunGit push -q origin "${branch}:main"}
RunGit push -q origin $tag

# gh keeps it a draft until everything is uploaded, so nobody is offered an update without files.
Step 'Publishing GitHub release'
$ErrorActionPreference='Continue'
$url=& $gh release create $tag @assets "$out\SHA256SUMS.txt" --title $tag --notes-file $notes --latest 2>&1|Select-Object -Last 1
if($LASTEXITCODE -ne 0){throw "gh release create failed (commit and tag are already pushed): $url"}
# No quotes inside the arguments: Windows PowerShell drops them.
$published=(& $gh release view $tag --json assets|Out-String|ConvertFrom-Json).assets|ForEach-Object{"$($_.name) $($_.digest)"}
foreach($file in $assets){
    $line="$(Split-Path $file -Leaf) sha256:$((Get-FileHash $file -Algorithm SHA256).Hash.ToLower())"
    if($published -notcontains $line){throw "Published at $url, but GitHub's copy differs from $file"}
}
Step "Released $tag ($sizes)"
Write-Output $url
