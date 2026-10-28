#Requires -Version 5.1
<#
.SYNOPSIS
  Verify the running KakaoTalk build and banner. -Apply tests hide/restore;
  -KeepApplied reapplies after the successful restore test.
  Evidence contains structural data only, without chat titles or local paths.
#>
[CmdletBinding()]
param(
  [string]$Binary = "$PSScriptRoot\..\target\debug\kakaotalk-qt6-adblocker.exe",
  [string]$Profile,
  [switch]$Apply,
  [switch]$KeepApplied,
  [ValidateRange(1, 60)][int]$ObserveSeconds = 5,
  [string]$Output = "$PSScriptRoot\..\evidence\private\live-apply-check.json"
)
$ErrorActionPreference = 'Stop'
if ($KeepApplied -and -not $Apply) { throw '-KeepApplied requires -Apply' }
$Binary = (Resolve-Path -LiteralPath $Binary).Path
$profileArgs = @()
if ($Profile) { $profileArgs = @('--profile', (Resolve-Path -LiteralPath $Profile).Path) }

function Invoke-BlockerJson([string[]]$CliArgs) {
  $text = & $Binary @profileArgs @CliArgs --json
  if ($LASTEXITCODE -ne 0) { throw "blocker $CliArgs failed: exit $LASTEXITCODE" }
  return (($text -join "`n") | ConvertFrom-Json)
}

function Assert-WindowState($Tree, $Baseline, $Handles, [bool]$Visible) {
  if ($Tree.target_pid -ne $Baseline.target_pid -or $Tree.main_hwnd -ne $Baseline.main_hwnd) {
    throw 'Target process or main window changed during the check'
  }
  $main = @($Tree.windows | Where-Object { $_.hwnd -eq $Baseline.main_hwnd })
  if ($main.Count -ne 1 -or -not $main[0].visible) { throw 'Main window is no longer visible' }
  $originalMain = $Baseline.windows | Where-Object { $_.hwnd -eq $Baseline.main_hwnd }
  if (($main[0].rect | ConvertTo-Json -Compress) -ne ($originalMain.rect | ConvertTo-Json -Compress)) {
    throw 'Main window geometry changed during the check'
  }
  foreach ($handle in $Handles) {
    $node = @($Tree.windows | Where-Object { $_.hwnd -eq $handle })
    if ($node.Count -ne 1 -or $node[0].visible -ne $Visible) {
      throw "Banner $handle did not reach visible=$Visible"
    }
  }
}

$report = [ordered]@{
  schema_version = 1
  observed_at = (Get-Date).ToString('o')
  passed = $false
  verified_scope = 'advertisement_hwnd_visibility_only'
  layout_reflow_verified = $false
}
$needsRestore = $false
# Test independent of the caller's working directory, including EXE-only use.
Push-Location ([System.IO.Path]::GetTempPath())
try {
  $inspect = Invoke-BlockerJson @('--inspect')
  if (-not $inspect.verification.verified) { throw 'Running binary is not verified by the profile' }
  $before = Invoke-BlockerJson @('--dump-tree')
  if ($before.stats.incomplete -ne 0) { throw 'Incomplete window snapshot' }
  $shadow = Invoke-BlockerJson @('--shadow')
  $handles = @($shadow.rows | Where-Object { $_.decision -eq 'CONFIRMED_AD' } | ForEach-Object { $_.hwnd })
  if ($handles.Count -eq 0) { throw 'No confirmed banner; apply cannot be verified' }
  $report.profile_id = $inspect.profile_id
  $report.build_verification = $inspect.verification
  $report.target_pid = $before.target_pid
  $report.main_hwnd = $before.main_hwnd
  $report.banner_hwnds = $handles
  $report.shadow_mutations = $shadow.mutations
  $report.mode = 'read-only'
  if ($Apply) {
    Assert-WindowState $before $before $handles $true
    $needsRestore = $true
    $applied = Invoke-BlockerJson @('--apply')
    if ($applied.journal_save_error) { throw 'Restore journal was not saved' }
    if ($applied.mutations -ne $handles.Count -or (Compare-Object $handles @($applied.hidden))) {
      throw 'Apply did not hide exactly the confirmed banners'
    }
    Start-Sleep -Seconds $ObserveSeconds
    $hidden = Invoke-BlockerJson @('--dump-tree')
    Assert-WindowState $hidden $before $handles $false
    $report.hidden_verified = $true
    $report.observed_seconds = $ObserveSeconds
    $restored = Invoke-BlockerJson @('--restore-and-exit')
    if ($restored.journal_save_error) { throw 'Restored journal was not saved' }
    $shown = Invoke-BlockerJson @('--dump-tree')
    Assert-WindowState $shown $before $handles $true
    $needsRestore = $false
    $report.restore_verified = $true
    $report.main_visible_and_geometry_unchanged = $true
    $report.mode = 'apply-restore'
    if ($KeepApplied) {
      $needsRestore = $true
      $reapplied = Invoke-BlockerJson @('--apply')
      if ($reapplied.journal_save_error) { throw 'Reapply journal was not saved' }
      if ($reapplied.mutations -ne $handles.Count -or (Compare-Object $handles @($reapplied.hidden))) {
        throw 'Reapply did not hide exactly the confirmed banners'
      }
      Assert-WindowState (Invoke-BlockerJson @('--dump-tree')) $before $handles $false
      $needsRestore = $false
      $report.mode = 'apply-restore-reapply'
      $report.left_applied = $true
    }
  }
  $report.passed = $true
} catch {
  # Keep local error details on the console, out of shareable structural evidence.
  $report.failure = 'Live verification failed; see local console output'
  throw
} finally {
  try {
    if ($needsRestore) { $null = Invoke-BlockerJson @('--restore-and-exit') }
  } finally {
    Pop-Location
    $outputPath = [System.IO.Path]::GetFullPath($Output)
    $null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outputPath)
    $report | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 -LiteralPath $outputPath
  }
}
$report | ConvertTo-Json -Depth 8
