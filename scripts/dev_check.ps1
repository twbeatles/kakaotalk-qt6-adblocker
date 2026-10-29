#Requires -Version 5.1
<#
.SYNOPSIS
  로컬 품질 게이트: fmt + clippy(-D warnings) + 전체 테스트.
#>
$ErrorActionPreference = 'Stop'
$env:CARGO_INCREMENTAL = '0'

Write-Host "==> cargo fmt --check"
cargo fmt --all -- --check

Write-Host "==> cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

Write-Host "==> cargo test --workspace"
cargo test --workspace

Write-Host "==> cargo test -p qt6-app --example sign_update"
cargo test -p qt6-app --example sign_update

Write-Host "dev_check: ALL GREEN"
