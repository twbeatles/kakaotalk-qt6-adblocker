#Requires -Version 5.1
<#
.SYNOPSIS
  Verify native QML hide, layout growth, reappearance enforcement and restore
  against a running KakaoTalk. Stop the resident blocker first.
.DESCRIPTION
  Without pins the helper enforces its compiled profile pins, so a KakaoTalk
  build newer than the bundled profile is refused. For such a build, pass the
  live image pins (-PinExe/-PinQt, computed from the running install) only
  after verifying trust out of band (same basis as the resident watcher:
  `--self-check` shows signer_trusted=true for a profile-trusted signer).
  This mirrors what the watcher passes to the helper every day; the helper
  still enforces exe name, exact pin match, target lock and QML
  structure/geometry gates.
#>
[CmdletBinding()]
param(
  [string]$Helper = "$PSScriptRoot\..\target\reflow-helper\qt6-reflow.exe",
  [string]$Output = "$PSScriptRoot\..\evidence\private\live-reflow-check.json",
  [string]$PinExe = '',
  [string]$PinQt = ''
)
$ErrorActionPreference = 'Stop'
$Helper = (Resolve-Path -LiteralPath $Helper).Path
$control = Join-Path ([System.IO.Path]::GetTempPath()) ('qt6-reflow-check-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $control
$report = [ordered]@{ schema_version = 1; passed = $false; scope = 'native_qml_reflow'; observed_at = (Get-Date).ToString('o') }
function Node($Snapshot, [string]$Id) {
  if ($Snapshot.incomplete -ne 0) { throw 'Incomplete QML snapshot' }
  $found = @($Snapshot.relevant | Where-Object { $_.qml_id -eq $Id })
  if ($found.Count -ne 1) { throw "Expected exactly one $Id" }
  return $found[0]
}
try {
  $applyArgs = @('--apply', '--test-enforcement', '--control-dir', $control)
  if ($PinExe -ne '' -or $PinQt -ne '') {
    if ($PinExe -eq '' -or $PinQt -eq '') { throw '--PinExe and --PinQt must be given together' }
    $applyArgs += @('--pin-exe', $PinExe, '--pin-qt', $PinQt)
    Write-Host 'using live image pins (trust verified out of band)'
  }
  $lines = @(& $Helper @applyArgs)
  if ($LASTEXITCODE -ne 0) { throw "Native reflow failed: exit $LASTEXITCODE" }
  $applied = Get-Content -LiteralPath (Join-Path $control 'qt-reflow-apply.json') -Raw
  # The helper artifact is a state-field fragment, not a standalone object.
  $result = ('{' + $applied.Trim().TrimStart(',') + '}') | ConvertFrom-Json
  $restored = Get-Content -LiteralPath (Join-Path $control 'qt-reflow-restored.json') -Raw | ConvertFrom-Json
  $beforeMain = Node $result.before 'mainWindowContent'
  $afterMain = Node $result.after 'mainWindowContent'
  $restoredMain = Node $restored 'mainWindowContent'
  $beforeContent = Node $result.before 'content'
  $afterContent = Node $result.after 'content'
  $restoredContent = Node $restored 'content'
  if (-not (Node $result.before 'bannerLoader').visible) { throw 'Banner must be visible before the test' }
  if ((Node $result.after 'bannerLoader').visible -or (Node $result.after 'banner').visible) { throw 'Banner was not hidden' }
  foreach ($main in @($afterMain, $restoredMain)) {
    if (-not $main.visible -or $main.width -ne $beforeMain.width -or $main.height -ne $beforeMain.height) {
      throw 'Main window visibility or geometry changed'
    }
  }
  if ($afterContent.height -le $beforeContent.height -or [math]::Abs($afterContent.height - $afterMain.height) -gt 1) {
    throw 'Content did not expand into the advertisement area'
  }
  if (-not (Node $restored 'bannerLoader').visible -or -not (Node $restored 'banner').visible -or
      [math]::Abs($restoredContent.height - $beforeContent.height) -gt 1) { throw 'Original layout was not restored' }
  $enforced = @($lines | Where-Object { $_ -match '^\{"enforcement_corrected":true\}$' })
  if ($enforced.Count -ne 1) { throw 'Reappearance enforcement was not verified' }
  $report.hide_verified = $true
  $report.content_growth = $afterContent.height - $beforeContent.height
  $report.main_unchanged = $true
  $report.enforcement_verified = $true
  $report.restore_verified = $true
  $report.passed = $true
} finally {
  $outputPath = [System.IO.Path]::GetFullPath($Output)
  $null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outputPath)
  $report | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath $outputPath
}
$report | ConvertTo-Json -Depth 6
