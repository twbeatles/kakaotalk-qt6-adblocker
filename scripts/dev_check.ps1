#Requires -Version 5.1
<#
.SYNOPSIS
  Native fixtures, format, lint, Rust tests and release packaging gate.
#>
$ErrorActionPreference = 'Stop'
$previousIncremental = $env:CARGO_INCREMENTAL
$env:CARGO_INCREMENTAL = '0'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
  & "$PSScriptRoot/build_native_reflow.ps1"
  if ($LASTEXITCODE -ne 0) { throw 'Native runtime gate failed' }
  cargo fmt --all -- --check
  if ($LASTEXITCODE -ne 0) { throw 'Format gate failed' }
  cargo clippy --workspace --all-targets -- -D warnings
  if ($LASTEXITCODE -ne 0) { throw 'Clippy gate failed' }
  cargo test --workspace
  if ($LASTEXITCODE -ne 0) { throw 'Workspace tests failed' }
  cargo test -p qt6-app --example sign_update
  if ($LASTEXITCODE -ne 0) { throw 'Signer tests failed' }
  & "$PSScriptRoot/test_release_validation.ps1"
  & "$PSScriptRoot/test_privacy_scan.ps1"
  & "$PSScriptRoot/privacy_scan.ps1"
  cargo build --release --locked -p qt6-app -p qt6-updater
  if ($LASTEXITCODE -ne 0) { throw 'Release build failed' }
  Write-Host 'dev_check: ALL GREEN'
} finally {
  $env:CARGO_INCREMENTAL = $previousIncremental
  Pop-Location
}
