# Builds the Windows downloads into target\dist:
#
#   Jolly-Budget-<version>-windows-x64.msi            installer (Program Files, Start menu)
#   Jolly-Budget-<version>-windows-x64-portable.zip   jolly-budget-desktop.exe with its licences
#
# The portable download is a zip rather than a bare .exe because the app's font (OB Sans, under
# the SIL Open Font License) must travel with its licence.
#
# Needs Rust and the WiX Toolset v6 (`dotnet tool install --global wix --version 6.0.2`).
#
#   powershell -File scripts\package-windows.ps1 [-Destination target\dist] [-SkipBuild]
param(
    [string]$Destination = "",
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
if (-not $Destination) { $Destination = Join-Path $root 'target\dist' }
$match = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"' |
    Select-Object -First 1
$version = $match.Matches[0].Groups[1].Value
$buildLabel = if ($env:BUILD_LABEL) { $env:BUILD_LABEL } else { $version }

if (-not $SkipBuild) {
    cargo build --locked --release -p ob-desktop -p ob-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}
$exe = Join-Path $root 'target\release\jolly-budget-desktop.exe'
if (-not (Test-Path $exe)) { throw "Desktop executable not found at $exe" }
New-Item -ItemType Directory -Force -Path $Destination | Out-Null

$cli = Join-Path $root 'target\release\jb-cli.exe'
if (-not (Test-Path $cli)) { throw "CLI executable not found at $cli" }

$licences = @(
    (Join-Path $root 'LICENSE-MIT'),
    (Join-Path $root 'LICENSE-APACHE'),
    (Join-Path $root 'crates\ob-desktop\assets\fonts\OFL.txt')
)
$help = Join-Path $root 'target\jolly-budget-help.zip'
if (-not (Test-Path $help)) { throw 'Build the user guide first. See documentation/README.md.' }
$portable = Join-Path $Destination "Jolly-Budget-$buildLabel-windows-x64-portable.zip"
Compress-Archive -Path (@($exe, $cli, $help) + $licences) -DestinationPath $portable -Force

$msi = Join-Path $Destination "Jolly-Budget-$buildLabel-windows-x64.msi"
wix build -arch x64 -d "Version=$version" -d "Root=$root" -o $msi `
    (Join-Path $root 'packaging\windows\jolly-budget.wxs')
if ($LASTEXITCODE -ne 0) { throw "wix build failed" }

Write-Output $portable
Write-Output $msi
