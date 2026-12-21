#Requires -Version 5.1
# NOTE: 이 파일은 UTF-8 BOM으로 저장되어 있다 (PS 5.1 파서의 비ASCII 처리).
<#
.SYNOPSIS
  릴리스 실행 파일에 Authenticode 코드 서명을 한다 (UX-012).
.DESCRIPTION
  서명 인증서는 환경 변수로만 받는다 (저장소에 비밀을 두지 않는다).
    QT6ADB_SIGN_THUMBPRINT     CurrentUser\My 또는 LocalMachine\My의 인증서 지문
    QT6ADB_SIGN_PFX            PFX 파일 경로 (지문 대신)
    QT6ADB_SIGN_PFX_PASSWORD   PFX 암호
    QT6ADB_SIGN_TIMESTAMP_URL  RFC 3161 타임스탬프 서버 (기본 http://timestamp.digicert.com)
    QT6ADB_SIGNTOOL            signtool.exe 경로 (기본: Windows SDK 최신 x64)
  설정이 없으면 건너뛴다. -Require면 설정이 없을 때 실패한다.

  서명 순서: 내장 관계 때문에 네이티브 헬퍼·업데이터를 먼저 서명한 뒤 앱을
  빌드·서명한다 (앱이 두 실행 파일을 빌드 시점에 내장한다). update.json의
  해시는 서명이 끝난 앱 EXE로 계산해야 한다.
.EXAMPLE
  $env:QT6ADB_SIGN_THUMBPRINT = '<40 hex>'
  .\scripts\sign_binaries.ps1 -Path target\release\qt6-updater.exe -Require
#>
[CmdletBinding()]
param(
    [string[]]$Path = @(),
    [switch]$Require,
    [switch]$NoTimestamp,
    [switch]$AllowUntrusted
)

function Get-CodeSignConfig {
    $thumb = $env:QT6ADB_SIGN_THUMBPRINT
    $pfx = $env:QT6ADB_SIGN_PFX
    if (-not [string]::IsNullOrWhiteSpace($thumb)) {
        return @{ Kind = 'thumbprint'; Value = ($thumb -replace '\s', '') }
    }
    if (-not [string]::IsNullOrWhiteSpace($pfx)) {
        if (-not (Test-Path -LiteralPath $pfx)) { throw "QT6ADB_SIGN_PFX not found: $pfx" }
        return @{ Kind = 'pfx'; Value = $pfx; Password = $env:QT6ADB_SIGN_PFX_PASSWORD }
    }
    return $null
}

function Get-SignTool {
    if ($env:QT6ADB_SIGNTOOL) {
        if (-not (Test-Path -LiteralPath $env:QT6ADB_SIGNTOOL)) { throw "QT6ADB_SIGNTOOL not found: $env:QT6ADB_SIGNTOOL" }
        return $env:QT6ADB_SIGNTOOL
    }
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem -Path $kits -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.Directory.Name -eq 'x64' } |
        Sort-Object { $_.Directory.Parent.Name } -Descending |
        Select-Object -First 1
    if (-not $found) { throw 'signtool.exe not found: install the Windows SDK or set QT6ADB_SIGNTOOL' }
    return $found.FullName
}

function Invoke-CodeSign {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string[]]$Path,
        [switch]$Require,
        [switch]$NoTimestamp,
        [switch]$AllowUntrusted
    )
    $config = Get-CodeSignConfig
    if (-not $config) {
        if ($Require) { throw 'code signing required but no certificate is configured (QT6ADB_SIGN_THUMBPRINT or QT6ADB_SIGN_PFX)' }
        Write-Warning 'code signing skipped: no certificate configured. Unsigned EXEs trigger SmartScreen warnings.'
        return $false
    }
    $signtool = Get-SignTool
    $arguments = @('sign', '/fd', 'SHA256', '/d', 'KakaoTalk Qt6 AdBlocker')
    if (-not $NoTimestamp) {
        $ts = $env:QT6ADB_SIGN_TIMESTAMP_URL
        if ([string]::IsNullOrWhiteSpace($ts)) { $ts = 'http://timestamp.digicert.com' }
        $arguments += @('/tr', $ts, '/td', 'SHA256')
    }
    if ($config.Kind -eq 'thumbprint') {
        $arguments += @('/sha1', $config.Value)
    } else {
        $arguments += @('/f', $config.Value)
        if ($config.Password) { $arguments += @('/p', $config.Password) }
    }
    foreach ($file in $Path) {
        if (-not (Test-Path -LiteralPath $file)) { throw "missing: $file" }
        Write-Host "==> code sign: $file"
        & $signtool @arguments $file | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "signtool failed for $file (exit $LASTEXITCODE)" }
        $signature = Get-AuthenticodeSignature -LiteralPath $file
        $accepted = $signature.Status -eq 'Valid' -or
            ($AllowUntrusted -and $signature.SignerCertificate -and $signature.Status -ne 'HashMismatch')
        if (-not $accepted) { throw "signature check failed for ${file}: $($signature.Status)" }
        Write-Host ("    signed by {0} ({1})" -f $signature.SignerCertificate.Subject, $signature.Status)
    }
    return $true
}

if ($MyInvocation.InvocationName -ne '.') {
    $ErrorActionPreference = 'Stop'
    if ($Path.Count -eq 0) { throw 'usage: sign_binaries.ps1 -Path <exe> [-Path <exe>...] [-Require]' }
    [void](Invoke-CodeSign -Path $Path -Require:$Require -NoTimestamp:$NoTimestamp -AllowUntrusted:$AllowUntrusted)
}
