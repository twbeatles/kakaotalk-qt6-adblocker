#Requires -Version 5.1
<#
.SYNOPSIS
  스모크 체크: 읽기 전용 관찰로 실측 파이프라인을 검증한다. 변경 없음.
  카카오톡 미실행 시 타깃 없음(종료 6)을 정상 케이스로 보고한다.
#>
$ErrorActionPreference = 'Stop'
$env:CARGO_INCREMENTAL = '0'

cargo build -p qt6-app 2>$null
$bin = ".\target\debug\kakaotalk-qt6-adblocker.exe"
if (-not (Test-Path $bin)) { throw "binary not found: $bin" }

Write-Host "==> --self-check"
& $bin --self-check
if ($LASTEXITCODE -ne 0) { throw "--self-check failed: $LASTEXITCODE" }

Write-Host "==> --dump-tree (read-only)"
& $bin --dump-tree | Out-Null
if ($LASTEXITCODE -eq 6) {
  Write-Host "target not running (exit 6): observation skipped, pipeline OK"
} elseif ($LASTEXITCODE -ne 0) {
  throw "--dump-tree failed: $LASTEXITCODE"
}

Write-Host "==> --shadow (read-only)"
& $bin --shadow | Out-Null
if ($LASTEXITCODE -eq 6) {
  Write-Host "target not running (exit 6): observation skipped, pipeline OK"
} elseif ($LASTEXITCODE -ne 0) {
  throw "--shadow failed: $LASTEXITCODE"
}

Write-Host "smoke_check: READ-ONLY PIPELINE OK"
