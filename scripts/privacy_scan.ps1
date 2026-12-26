#Requires -Version 5.1
<#
.SYNOPSIS
  Reject tracked sensitive artifacts and local user paths inside tracked files.
.DESCRIPTION
  Reads file contents, not just names. Only "path:line" is reported so the log
  never repeats the leaked text. Pass -Path to scan explicit files instead of
  the tracked files of this repository.
#>
param([string[]]$Path)
$ErrorActionPreference = 'Stop'

# Allowed: <placeholder> and the fictional user "me" used by test fixtures.
# The patterns are written so that they do not match their own source text.
$patterns = @(
  'soul[b]',
  '[A-Z]:[\\/]+Users(?>[\\/]+)(?!<|me[\\/])',
  '[A-Z]:[\\/]+twbeatles-repos'
)
$artifact = '(^|/)evidence/private/|\.(log|bak|key|zip)$|(^|/)KakaoTalk_Setup\.exe$'
$binary = '\.(png|ico|exe|dll)$'

$root = (Split-Path -Parent $PSScriptRoot) + '\'
if (-not $Path) {
  Push-Location $root
  try {
    $tracked = @(git -c core.quotepath=off ls-files)
    if ($LASTEXITCODE -ne 0 -or $tracked.Count -eq 0) { throw 'privacy gate failed: cannot list tracked files' }
    $Path = @($tracked | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { (Resolve-Path -LiteralPath $_).ProviderPath })
  } finally { Pop-Location }
} else {
  $tracked = @($Path | ForEach-Object { $_ -replace '\\', '/' })
}

$bad = @($tracked | Where-Object { $_ -match $artifact })
if ($bad.Count -gt 0) { throw "privacy gate failed: tracked sensitive artifacts:`n$($bad -join "`n")" }

$text = @($Path | Where-Object { $_ -notmatch $binary })
$hits = @()
if ($text.Count -gt 0) {
  $hits = @(Select-String -LiteralPath $text -Pattern $patterns -Encoding UTF8 | ForEach-Object { "$($_.Path.Replace($root, '')):$($_.LineNumber)" })
}
if ($hits.Count -gt 0) { throw "privacy gate failed: local user paths in tracked files:`n$($hits -join "`n")" }
Write-Host "privacy gate: clean ($($text.Count) files read)"
