$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $Root

Write-Host "==> Running Rust tests..."
cargo test -p savesync-core -p savesync-deck-cli

Write-Host "==> Building SaveSync Windows app (savesync.exe)..."
cargo build --release -p savesync-win

$Dist = Join-Path $Root "dist-release\SaveSync-Windows-x64"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Dist "data") | Out-Null

Copy-Item (Join-Path $Root "target\release\savesync.exe") (Join-Path $Dist "savesync.exe") -Force
Copy-Item (Join-Path $Root "data\save_manifest.json.gz") (Join-Path $Dist "data\save_manifest.json.gz") -Force
Copy-Item (Join-Path $Root "README.md") (Join-Path $Dist "README.md") -Force
Copy-Item (Join-Path $Root "LICENSE") (Join-Path $Dist "LICENSE") -Force

$RcloneExe = Join-Path $Dist "rclone.exe"
if (-not (Test-Path $RcloneExe)) {
    $RcloneUrl = "https://downloads.rclone.org/v1.69.1/rclone-v1.69.1-windows-amd64.zip"
    $TmpZip = Join-Path $env:TEMP "rclone-win.zip"
    $TmpDir = Join-Path $env:TEMP "rclone-win"
    Invoke-WebRequest -Uri $RcloneUrl -OutFile $TmpZip
    Expand-Archive -Path $TmpZip -DestinationPath $TmpDir -Force
    $Found = Get-ChildItem -Path $TmpDir -Filter "rclone.exe" -Recurse | Select-Object -First 1
    Copy-Item $Found.FullName $RcloneExe -Force
}

$CargoToml = Get-Content (Join-Path $Root "Cargo.toml") -Raw
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
} else {
    throw "Could not parse version from Cargo.toml"
}

$OutZip = Join-Path $Root "dist-release\SaveSync-Windows-x64-v$Version.zip"
if (Test-Path $OutZip) { Remove-Item $OutZip -Force }
Compress-Archive -Path "$Dist\*" -DestinationPath $OutZip
Write-Host "Built $OutZip"
