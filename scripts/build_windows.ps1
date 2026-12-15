$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $Root

Write-Host "==> Running Rust tests..."
cargo test --locked -p savesync-core -p savesync-deck-cli
if ($LASTEXITCODE) { throw "Rust tests failed" }

Write-Host "==> Building SaveSync Windows app (savesync.exe)..."
cargo build --locked --release -p savesync-win
if ($LASTEXITCODE) { throw "Rust build failed" }

python scripts/package.py --windows target/release/savesync.exe
if ($LASTEXITCODE) { throw "Windows packaging failed" }
