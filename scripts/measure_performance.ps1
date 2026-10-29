#Requires -Version 5.1
<#
.SYNOPSIS
  트레이 상주 6초 벤치마크 (상대 경로, 다른 PC 호환).
  종료 후 복원 요청으로 마무리한다.
#>
$ErrorActionPreference = 'SilentlyContinue'
$bin = Join-Path $PSScriptRoot '..\target\release\kakaotalk-qt6-adblocker.exe'
$bin = (Resolve-Path -LiteralPath $bin -ErrorAction SilentlyContinue).Path
if (-not $bin) { throw 'release binary not found: target\release\kakaotalk-qt6-adblocker.exe (先 cargo build --release)' }

Write-Host "Starting benchmark: $bin"
$proc = Start-Process -FilePath $bin -ArgumentList '--tray' -PassThru
Start-Sleep -Seconds 2

$samples = @()
for ($idx = 0; $idx -lt 6; $idx++) {
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($p) {
        $p.Refresh()
        $samples += [PSCustomObject]@{
            Sample       = $idx + 1
            WorkingSetMB = [math]::Round($p.WorkingSet64 / 1MB, 2)
            PrivateMB    = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
            CpuSec       = [math]::Round($p.CPU, 3)
            Handles      = $p.HandleCount
            Threads      = $p.Threads.Count
        }
    }
    Start-Sleep -Milliseconds 1000
}

Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
& $bin --restore-and-exit | Out-Null

$samples | Format-Table -AutoSize
$avgWs = ($samples | Measure-Object -Property WorkingSetMB -Average).Average
$avgPm = ($samples | Measure-Object -Property PrivateMB -Average).Average
$maxCpu = ($samples | Measure-Object -Property CpuSec -Maximum).Maximum
Write-Host ('Average Working Set: {0:N2} MB' -f $avgWs)
Write-Host ('Average Private Bytes: {0:N2} MB' -f $avgPm)
Write-Host ('Total CPU Time used across 6s: {0:N3} s' -f $maxCpu)
