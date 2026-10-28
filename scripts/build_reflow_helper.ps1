#Requires -Version 5.1
[CmdletBinding()]
param([switch]$InstallDependencies)
$ErrorActionPreference='Stop'
$repoRoot=Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
  if ($InstallDependencies) {
    $pipPreference=$ErrorActionPreference
    $ErrorActionPreference='Continue'
    python -m pip install --disable-pip-version-check --upgrade --target target/reflow-probe-deps -r scripts/experimental/build-requirements.txt 2>&1 | ForEach-Object { Write-Host $_ }
    $pipExit=$LASTEXITCODE
    $ErrorActionPreference=$pipPreference
    if ($pipExit -ne 0) { throw 'Frida/PyInstaller dependency install failed' }
  }
  $agentPath=Join-Path $repoRoot 'scripts/experimental/qt_reflow_agent.js'
  $profilePath=Join-Path $repoRoot 'scripts/experimental/reflow-profile.json'
  $savedPreference=$ErrorActionPreference
  $priorPythonPath=$env:PYTHONPATH
  $env:PYTHONPATH=(Join-Path $repoRoot 'target/reflow-probe-deps') + [System.IO.Path]::PathSeparator + $priorPythonPath
  $ErrorActionPreference='Continue' # PyInstaller logs normal progress to stderr.
  python -m PyInstaller --noconfirm --clean --noupx --onefile --name qt6-reflow `
    --distpath target/reflow-helper --workpath target/reflow-helper-build `
    --specpath target/reflow-helper-spec --paths target/reflow-probe-deps `
    --collect-all frida --copy-metadata frida `
    --add-data "$agentPath;qt-reflow" --add-data "$profilePath;qt-reflow" `
    scripts/experimental/qt_reflow_probe.py 2>&1 | ForEach-Object { Write-Host $_ }
  $helperExit=$LASTEXITCODE
  $env:PYTHONPATH=$priorPythonPath
  $ErrorActionPreference=$savedPreference
  if ($helperExit -ne 0) { throw 'Standalone reflow helper build failed' }
  $helper=(Resolve-Path -LiteralPath target/reflow-helper/qt6-reflow.exe).Path
  $env:QT6_REFLOW_HELPER_PATH=$helper
  Write-Host "Helper ready: $helper"
  Write-Host 'QT6_REFLOW_HELPER_PATH set for subsequent cargo builds in this shell.'
} finally { Pop-Location }
