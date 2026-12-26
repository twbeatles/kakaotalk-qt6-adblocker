#Requires -Version 5.1
<#
.SYNOPSIS
  Prove that the privacy gate rejects leaked content and accepts clean files.
#>
$ErrorActionPreference = 'Stop'
$scan = Join-Path $PSScriptRoot 'privacy_scan.ps1'
$dir = Join-Path (Split-Path -Parent $PSScriptRoot) ('target/privacy-fixture-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dir -Force | Out-Null

function Test-Rejected([string]$Name, [string]$Body, [string]$Reason) {
  $file = Join-Path $dir $Name
  [IO.File]::WriteAllText($file, $Body)
  try { & $scan -Path $file } catch {
    if ($_.Exception.Message -notlike "*$Reason*") { throw }
    if ($Body -and $_.Exception.Message.Contains($Body)) { throw 'The gate repeated the leaked text' }
    return $true
  }
  return $false
}

try {
  # Built at run time so that this file stays clean.
  $home1 = 'C:' + '\Users\' + 'someone\project'
  $escaped = $home1.Replace('\', '\\')
  $repo = 'c:' + '\twbeatles-' + 'repos\x'
  foreach ($body in @($home1, $escaped, $home1.Replace('\', '/'), $repo)) {
    if (-not (Test-Rejected 'leak.md' "note $body" 'local user paths')) { throw "Leak was accepted (length $($body.Length))" }
  }
  if (-not (Test-Rejected 'session.log' 'log-body-marker' 'sensitive artifacts')) { throw 'Log artifact was accepted' }
  $clean = 'C:' + '\Users\' + '<name>\app and C:' + '\Users\' + 'me\app and ' + ('C:' + '\Users\' + 'me\app').Replace('\', '\\') + ' and %APPDATA%\app'
  if (Test-Rejected 'clean.md' $clean 'privacy gate') { throw 'Clean file was rejected' }
  Write-Host 'privacy gate self-test: ok'
} finally {
  Remove-Item -LiteralPath $dir -Recurse -Force
}
