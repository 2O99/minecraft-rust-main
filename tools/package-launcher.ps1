# Builds the launcher people are sent: dist\CheatBreaker Launcher.exe.
#
# The client and the launcher are built in release with the C runtime linked
# in (+crt-static), so they run on a Windows without the Visual C++
# redistributable. They go to their own target directory, so a client
# running from target\release is left alone. cb-pack then appends the client
# and CheatBreaker's resources to the launcher; Mojang's files are not
# carried (the launcher fetches them from Mojang, or copies them from the
# player's .minecraft).
#
#   powershell -ExecutionPolicy Bypass -File tools\package-launcher.ps1
#       [-TargetDir <dir>] [-Resources <src\main\resources>] [-Jar <1.7.10.jar>] [-Out <exe>]

param(
    [string]$TargetDir = (Join-Path $PSScriptRoot '..\target\dist'),
    [string]$Resources = (Join-Path $PSScriptRoot '..\..\Tellinq-CB-1.7.10\src\main\resources'),
    [string]$Jar = (Join-Path $env:APPDATA '.minecraft\versions\1.7.10\1.7.10.jar'),
    [string]$Out = (Join-Path $PSScriptRoot '..\dist\CheatBreaker Launcher.exe')
)

# Not $ErrorActionPreference = 'Stop': Windows PowerShell turns each line a
# native command writes to stderr (cargo's progress) into an error when the
# output is redirected, and would stop there. Native commands are checked
# through $LASTEXITCODE instead.
$repo = Resolve-Path (Join-Path $PSScriptRoot '..') -ErrorAction Stop
$triple = 'x86_64-pc-windows-msvc'
$bin = Join-Path $TargetDir "$triple\release"

# With an explicit --target the flag reaches only what is shipped, not the
# build scripts and procedural macros.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
Push-Location $repo
try {
    cargo build --offline --release --target $triple --target-dir $TargetDir -p mc-client --bin mc-client
    if ($LASTEXITCODE -ne 0) { throw 'Building the client failed.' }
    cargo build --offline --release --target $triple --target-dir $TargetDir -p mc-launcher --bins
    if ($LASTEXITCODE -ne 0) { throw 'Building the launcher failed.' }
} finally {
    Pop-Location
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
}

New-Item -ItemType Directory -Force -Path (Split-Path $Out) -ErrorAction Stop | Out-Null
& (Join-Path $bin 'cb-pack.exe') `
    --launcher (Join-Path $bin 'cb-launcher.exe') `
    --client (Join-Path $bin 'mc-client.exe') `
    --resources $Resources `
    --jar $Jar `
    --out $Out
if ($LASTEXITCODE -ne 0) { throw 'Packing failed.' }
